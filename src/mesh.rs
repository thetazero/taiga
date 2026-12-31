//! Turns a chunk's blocks into the faces to draw.

use crate::light::{self, ChunkLight, Level, Light, Lights, eighth};
use crate::{crates, textures, turning};
use glam::{IVec3, Mat3, Quat, Vec3};
use std::sync::Arc;
use taiga_sim::Sim;
use taiga_sim::block::{Bed, Torch};
use taiga_sim::chunk::{HEIGHT, SIZE, in_chunk};
use taiga_sim::driving::driven_from;
use taiga_sim::forge_doors::ForgeDoor;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::litter::{GRID, Litter};
use taiga_sim::places::{PlaceSet, Places};
use taiga_sim::rails::Track;
use taiga_sim::shape::{self, Beam, CROSS, Flap, Hung, MillPart, PIXEL, Part, Steps};
use taiga_sim::torches::TorchKind;
use taiga_sim::trapdoors::{LID, Trapdoor};
use taiga_sim::water::{FULL, around_block, sixteenths};
use taiga_sim::{Block, Chunk, ChunkPos, Item, Metal, World};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// Texture u and v (0 to 16, and v with `SWAYS` or `SWINGS`), texture layer (see `textures::corner`), brightness (0 to 255).
    pub tex: [u8; 4],
    /// Daylight and the light of lamps, and how much of an animal is red (0 to 255). Smoke's third is alpha, that of what
    /// `SWAYS` is how loose it is, as in `Looseness`, in tenths of a block, and that of what's about to be placed is its
    /// stress. The lower half of the fourth is the color of lamps, as in `Level::lamps`, and the upper half is how much
    /// warmth of its own it has, up to a body's: see `set_heat`.
    pub level: [u8; 4],
}

impl Vertex {
    /// Its texture.
    pub fn layer(&self) -> u16 {
        let [u, v, low, _] = self.tex;
        textures::from_corner([u, v, low]).1
    }

    /// Give it warmth of its own, up to 255 for a body's.
    pub fn set_heat(&mut self, heat: u8) {
        self.level[3] = self.level[3] & light::HUES | heat & !light::HUES;
    }

    fn set_layer(&mut self, layer: u16) {
        let [u, v, low, light] = self.tex;
        let [u, v, low] = textures::corner(textures::from_corner([u, v, low]).0, layer);
        self.tex = [u, v, low, light];
    }
}

/// Added to a vertex's v: it moves with the leaves of a tree in the wind, or it's on the leaf of a door.
pub const SWAYS: u8 = 1 << 5;
pub const SWINGS: u8 = 2 << 5;

/// How far from logs leaves are as loose as can be, in blocks.
const LOOSE: i32 = 3;

/// How a surface is lit.
#[derive(Clone, Copy)]
pub struct Lit {
    /// How bright it is for the light it's in, 0 to 1.
    pub shade: f32,
    pub level: Level,
}

impl Lit {
    pub fn vertex(self, pos: Vec3, uv: [u8; 2], layer: u16) -> Vertex {
        let [u, v, layer] = textures::corner(uv, layer);
        Vertex { pos: pos.to_array(), tex: [u, v, layer, (self.shade * 255.0) as u8], level: self.level.bytes() }
    }

    /// What's in a cell, with the light at a point: darker if it's under something.
    pub fn at(sim: &Sim, lights: &Lights, cell: IVec3, light_at: Vec3) -> Self {
        Self { shade: if sim.world.sees_sky(cell) { 1.0 } else { 0.8 }, level: lights.at(light_at) }
    }

    /// What someone who's at a point is lit by, who may be in loose snow.
    pub fn someone(sim: &Sim, lights: &Lights, at: Vec3) -> Self {
        let cell = at.floor().as_ivec3();
        let over = sim.world.over_loose_snow(cell);
        Self::at(sim, lights, over, at + (over - cell).as_vec3())
    }

    pub fn times(self, shade: f32) -> Self {
        Self { shade: self.shade * shade, ..self }
    }

    /// Halfway from this to another.
    fn between(self, other: Self) -> Self {
        self.towards(other, 0.5)
    }

    /// Some of the way from this to another, 0 to 1.
    fn towards(self, other: Self, far: f32) -> Self {
        let shade = self.shade + (other.shade - self.shade) * far;
        Self { shade, level: self.level.towards(other.level, far) }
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
    buried: Places<IVec3, u8>,
    /// How full the topmost blocks of water are, in sixteenths, unless it's as usual. Also right around it.
    fills: Places<IVec3, u8>,
    /// Logs whose bark animals ate.
    stripped: PlaceSet<IVec3>,
}

impl Neighborhood {
    /// `None` until all nine are loaded, and it has its grass and snow.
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
        Some(Self {
            pos,
            chunks: chunks.try_into().ok()?,
            buried: world.buried_in(pos),
            fills: world.fills_around(pos),
            stripped: world.stripped_in(pos),
        })
    }

    pub fn mesh(&self) -> Mesh {
        self.mesh_in(Light::new(&self.chunks))
    }

    fn mesh_in(&self, light: Light) -> Mesh {
        let blocks = Padded::new(self, light);
        let mut mesh = Mesh { solid: Vec::new(), water: Vec::new(), light: blocks.light.middle() };
        let mut looseness = None;
        for x in 0..SIZE {
            for z in 0..SIZE {
                let top = blocks.tops[Padded::column(IVec3::new(x, 0, z)) as usize];
                // Small things stand on top of the highest solid block; grass is two blocks high, and
                // snow can be deeper than what stands in it.
                for y in 0..=(top + 3).max(self.chunks[4].water_top(x, z)).min(HEIGHT - 1) {
                    let p = IVec3::new(x, y, z);
                    let block = blocks.get(p);
                    if block != Block::Air && !blocks.is_walled_in(p, block) {
                        let at = IVec3::new(self.pos.x * SIZE, 0, self.pos.z * SIZE) + p;
                        let before = mesh.solid.len();
                        match blocks.around(p) {
                            Some(ice) if ice.is_ice() => {
                                let base = at.as_vec3();
                                // It's a bit lower than other ice, so that what's in it shows. Snow lies on both.
                                let is_buried = self.buried.get(&(at + IVec3::Y)).is_some_and(|&layers| layers > 0);
                                let is_under_snow = is_buried || blocks.get(p + IVec3::Y).snow().is_some();
                                let high = if is_under_snow { 1.0 } else { FULL };
                                // It's dark in what's right on the block in it.
                                let is_under_block = blocks.get(p + IVec3::Y).is_opaque();
                                let lit_at = if is_under_block { p } else { p + IVec3::Y };
                                let (light, layer) = (plain_light(&blocks, lit_at), textures::layer(ice, 1));
                                add_box(&mut mesh.solid, Vec3::ZERO, Vec3::ONE.with_y(high), layer, light, |p| {
                                    base + p
                                });
                            }
                            Some(water) => add_block(&mut mesh, &blocks, self.pos, p, water, 0),
                            None => {}
                        }
                        let start = mesh.solid.len();
                        let buried = if block.stands_in_snow() { self.buried.get(&at).copied() } else { None };
                        add_block(&mut mesh, &blocks, self.pos, p, block, buried.unwrap_or(0));
                        leave_out_doubled(&mut mesh.solid, before, start);
                        if block.is_log() && self.stripped.contains(&at) {
                            let bark = textures::layer(block, 0);
                            for vertex in mesh.solid[start..].iter_mut().filter(|v| v.layer() == bark) {
                                vertex.set_layer(textures::stripped(block));
                            }
                        }
                        if blocks.moves_in_wind(p, block) {
                            let looseness = looseness.get_or_insert_with(|| Looseness::new(self, &blocks));
                            for vertex in &mut mesh.solid[start..] {
                                let mut corner = (Vec3::from(vertex.pos) - (at - p).as_vec3()).round().as_ivec3();
                                if !block.is_leaves() {
                                    // It goes along with the top of the leaves that it's on.
                                    corner.y = y;
                                }
                                vertex.level[2] = looseness.at(corner);
                                vertex.tex[1] |= SWAYS;
                            }
                        }
                    }
                }
            }
        }
        mesh
    }
}

/// What blocks look like by themselves, around where `at` zero is. What turns stands still.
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
    let mut faces = Neighborhood {
        pos: ChunkPos::new(0, 0),
        chunks,
        buried: Places::default(),
        fills: Places::default(),
        stripped: PlaceSet::default(),
    }
    .mesh()
    .solid;
    for vertex in &mut faces {
        vertex.pos = (Vec3::from(vertex.pos) - middle.as_vec3()).to_array();
        if vertex.tex[1] & SWAYS != 0 {
            vertex.level[2] = 0;
        }
        vertex.tex[1] &= SWAYS - 1;
    }
    for &(at, block) in blocks {
        if let Some(turner) = block.turner() {
            let place = turning::placed(at.as_vec3() + 0.5, block.axis(), 0.0);
            turning::build(&mut faces, turner, Lit { shade: 1.0, level: Level::OUTDOORS }, place);
        }
    }
    faces
}

/// What a block in the world looks like, as far as that doesn't depend on what's beside it. It isn't lit.
pub fn of_block(world: &World, at: IVec3) -> Vec<Vertex> {
    let pos = ChunkPos::of_block(at.x, at.z);
    let p = at - IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
    let blocks = [IVec3::NEG_Y, IVec3::ZERO, IVec3::Y].map(|to| world.at(at + to).unwrap_or_default());
    let mut mesh = Mesh { solid: Vec::new(), water: Vec::new(), light: ChunkLight::default() };
    let (column, buried) = (Padded::of_column(p, blocks), world.buried(at));
    add_block(&mut mesh, &column, pos, p, blocks[1], buried);
    mesh.solid
}

/// A chunk's blocks plus one more block on each side.
struct Padded {
    blocks: Vec<Block>,
    /// The highest block of each column that's solid or hangs there, like a torch, and the highest that shades what's
    /// under it.
    tops: Vec<i32>,
    shade: Vec<i32>,
    /// How high water ever was in each column.
    levels: Vec<i32>,
    light: Light,
    /// These are as in `Neighborhood`, but relative to the chunk.
    fills: Places<IVec3, u8>,
}

impl Padded {
    const WIDTH: i32 = SIZE + 2;

    fn new(around: &Neighborhood, light: Light) -> Self {
        let mut blocks = Vec::with_capacity((Self::WIDTH * Self::WIDTH * HEIGHT) as usize);
        let (mut tops, mut shade, mut levels) = (Vec::new(), Vec::new(), Vec::new());
        let origin = IVec3::new(around.pos.x * SIZE, 0, around.pos.z * SIZE);
        let fills = around.fills.iter().map(|(p, &fill)| (p - origin, fill)).collect();
        for x in -1..=SIZE {
            for z in -1..=SIZE {
                let index = (x.div_euclid(SIZE) + 1) * 3 + z.div_euclid(SIZE) + 1;
                let chunk = &around.chunks[index as usize];
                let (x, z) = in_chunk(x, z);
                let column = chunk.whole_column(x, z);
                blocks.extend_from_slice(&column);
                let top = chunk.top(x, z);
                // Torches, ladders, signs, trophies and bees' nests can be high up on what's in another column, and what's open on each other. Lava can be deep.
                let hangs = |b: Block| {
                    b.torch().is_some()
                        || b.is_ladder()
                        || b.is_sign()
                        || b.is_trophy()
                        || b.is_hive()
                        || b.is_opened()
                        || b.is_lava()
                };
                let hung = (top + 1..chunk.under_sky(x, z).len() as i32).rev().find(|&y| hangs(column[y as usize]));
                tops.push(hung.unwrap_or(top));
                levels.push(chunk.level(x, z));
                shade.push((0..=top).rev().find(|&y| column[y as usize].blocks_light()).unwrap_or(0));
            }
        }
        Self { blocks, tops, shade, levels, light, fills }
    }

    /// Nothing but a block, and those under and over it.
    fn of_column(p: IVec3, column: [Block; 3]) -> Self {
        let area = (Self::WIDTH * Self::WIDTH) as usize;
        let mut blocks = vec![Block::Air; area * HEIGHT as usize];
        for (y, block) in (p.y - 1..).zip(column).filter(|(y, _)| (0..HEIGHT).contains(y)) {
            blocks[(Self::column(p) * HEIGHT + y) as usize] = block;
        }
        let flat = || vec![0; area];
        let (light, fills) = (Light::default(), Places::default());
        Self { blocks, tops: flat(), shade: flat(), levels: flat(), light, fills }
    }

    /// What there is around the block in a cell, if that's in water: that, or some kind of ice.
    fn around(&self, p: IVec3) -> Option<Block> {
        self.fills.get(&p).filter(|_| self.get(p).holds_water()).map(|&fill| around_block(fill))
    }

    /// Whether there's water in a cell, even if there's thin ice on it, with a block in it or not.
    fn has_water(&self, p: IVec3) -> bool {
        self.around(p).unwrap_or(self.get(p)).is_water()
    }

    /// Whether there's ice that carries what's on it, with a block in it or not.
    fn has_ice(&self, p: IVec3) -> bool {
        self.around(p).unwrap_or(self.get(p)).is_ice()
    }

    /// Whether a block moves in the wind: leaves do, and what lies on them. Logs don't, nor do the hives on them.
    fn moves_in_wind(&self, p: IVec3, block: Block) -> bool {
        block.is_leaves() || ((block.is_snow() || block.is_nest()) && self.get(p - IVec3::Y).is_leaves())
    }

    /// How high the ground is at each corner of a column in the chunk, as far as trees that meet there go.
    fn roots(&self) -> Vec<i32> {
        let ground = |x: i32, z: i32| {
            let at = IVec3::new(x, 0, z);
            let is_ground = |y: &i32| {
                let block = self.get(at.with_y(*y));
                block.is_solid() && !block.is_leaves() && !block.is_log() && !block.is_snow()
            };
            (0..=self.tops[Self::column(at) as usize]).rev().find(is_ground).unwrap_or(0)
        };
        let corners = (0..=SIZE).flat_map(|x| (0..=SIZE).map(move |z| (x, z)));
        corners
            .map(|(x, z)| {
                [(x, z), (x - 1, z), (x, z - 1), (x - 1, z - 1)]
                    .map(|(x, z)| ground(x, z))
                    .into_iter()
                    .min()
                    .unwrap_or(0)
            })
            .collect()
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

    /// Whether nothing is drawn of a block, as with most that are underground. Doors and flaps are thinner than their cell, so
    /// they're always drawn.
    fn is_walled_in(&self, p: IVec3, block: Block) -> bool {
        block.is_opaque()
            && FACES.iter().all(|face| hides(self.get(p + face.0), block))
            && !block.is_door()
            && !block.is_flap()
    }

    fn sees_sky(&self, p: IVec3) -> bool {
        let shade = self.shade[Self::column(p) as usize];
        // What's over a step is in the same cell.
        p.y > shade || (p.y == shade && self.get(p).has_step())
    }

    /// The same, for an eighth of a cell.
    fn eighth_sees_sky(&self, at: IVec3) -> bool {
        let (p, within) = (cell_of(at), at & 1);
        let is_open = |y: i32| self.light.filled(p, self.get(p)) & eighth(within.with_y(y)) == 0;
        p.y > self.shade[Self::column(p) as usize] || (self.sees_sky(p) && (within.y..2).all(is_open))
    }

    /// Whether stairs or a slab fill an eighth of a cell. Trapdoors are too thin to.
    fn is_in_cut(&self, at: IVec3) -> bool {
        let (p, block) = (cell_of(at), self.get(cell_of(at)));
        block.is_cut() && self.light.filled(p, block) & eighth(at & 1) != 0
    }

    /// Whether there are stairs or slabs near a face, so that what's in front of it isn't all whole cells.
    fn is_by_cut(&self, front: IVec3, right: IVec3, up: IVec3) -> bool {
        self.light.has_cut && (-1..=1).any(|r| (-1..=1).any(|u| light::is_cut(self.get(front + right * r + up * u))))
    }
}

/// Whether what's in front of a side of a block hides that. Those who are down in loose snow see what's in it.
fn hides(front: Block, block: Block) -> bool {
    front.is_opaque() && (front != Block::Snow || block == Block::Snow)
}

/// The cell that an eighth of one is in. Those are counted in half blocks.
fn cell_of(eighth: IVec3) -> IVec3 {
    eighth >> 1
}

/// See `FACES`.
type Face = (IVec3, IVec3, IVec3, f32);

/// Each face's outward direction, and the directions right and up across it as
/// seen from outside, and how bright it is.
pub const FACES: [Face; 6] = [
    (IVec3::Y, IVec3::X, IVec3::NEG_Z, 1.0),
    (IVec3::NEG_Y, IVec3::X, IVec3::Z, 0.5),
    (IVec3::X, IVec3::NEG_Z, IVec3::Y, 0.68),
    (IVec3::NEG_X, IVec3::Z, IVec3::Y, 0.68),
    (IVec3::Z, IVec3::X, IVec3::Y, 0.84),
    (IVec3::NEG_Z, IVec3::NEG_X, IVec3::Y, 0.84),
];

/// How far leaves move in the wind at each corner of a chunk's blocks, as how far they are from what holds them, in tenths
/// of a block. It only depends on where the corner is, so leaves never come apart from each other, or from logs.
struct Looseness {
    /// How far the nearest log is, up to `LOOSE`.
    from_logs: Vec<u8>,
    /// As in `Padded::roots`.
    roots: Vec<i32>,
}

impl Looseness {
    const HIGH: i32 = HEIGHT + 1;

    fn new(around: &Neighborhood, blocks: &Padded) -> Self {
        let corners = (SIZE + 1) * (SIZE + 1) * Self::HIGH;
        let mut from_logs = vec![LOOSE as u8 * 10; corners as usize];
        // Logs of other chunks hold leaves in this one too.
        let columns = 1 - LOOSE..SIZE + LOOSE - 1;
        for (x, z) in columns.clone().flat_map(|x| columns.clone().map(move |z| (x, z))) {
            let chunk = &around.chunks[((x.div_euclid(SIZE) + 1) * 3 + z.div_euclid(SIZE) + 1) as usize];
            let column = chunk.under_sky(x, z);
            let mut y = 0;
            for run in column.chunk_by(|a, b| a.is_log() == b.is_log()) {
                let (bottom, top) = (y, y + run.len() as i32);
                y = top;
                if run[0].is_log() {
                    Self::hold(&mut from_logs, IVec3::new(x, bottom, z), top);
                }
            }
        }
        Self { from_logs, roots: blocks.roots() }
    }

    /// Logs on top of each other, from `bottom` up to `top`, hold what's around them.
    fn hold(from_logs: &mut [u8], bottom: IVec3, top: i32) {
        let near = |from: i32, to: i32, end: i32| (from - LOOSE + 1).max(0)..=(to + LOOSE - 1).min(end);
        let off = |at: i32, from: i32, to: i32| (from - at).max(at - to).max(0);
        for x in near(bottom.x, bottom.x + 1, SIZE) {
            for z in near(bottom.z, bottom.z + 1, SIZE) {
                for y in near(bottom.y, top, HEIGHT) {
                    let away = IVec3::new(
                        off(x, bottom.x, bottom.x + 1),
                        off(y, bottom.y, top),
                        off(z, bottom.z, bottom.z + 1),
                    );
                    let far = (away.as_vec3().length() * 10.0) as u8;
                    let held = &mut from_logs[Self::index(IVec3::new(x, y, z))];
                    *held = far.min(*held);
                }
            }
        }
    }

    fn index(corner: IVec3) -> usize {
        ((corner.x * (SIZE + 1) + corner.z) * Self::HIGH + corner.y) as usize
    }

    /// At a corner, relative to the chunk. Those near the ground are held by that.
    fn at(&self, corner: IVec3) -> u8 {
        let corner = corner.clamp(IVec3::ZERO, IVec3::new(SIZE, HEIGHT, SIZE));
        let high = corner.y - 1 - self.roots[(corner.x * (SIZE + 1) + corner.z) as usize];
        self.from_logs[Self::index(corner)].min(high.clamp(0, LOOSE) as u8 * 10)
    }
}

/// Whether there's air over water. Also under a block that's right over a lake, as the surface is a bit lower than that.
/// But not under one that's down in it: water is pressed against that, unless it's known to be less full.
fn is_surface(blocks: &Padded, p: IVec3) -> bool {
    let above = blocks.get(p + IVec3::Y);
    // Water around a block is always recorded, as `FULL` if nothing happened to it, however deep it is.
    let usual = if blocks.around(p).is_some() { (FULL * 16.0) as u8 } else { 16 };
    let is_part_full = blocks.fills.get(&p).map(|&f| sixteenths(f)).is_some_and(|fill| fill < 16 && fill != usual);
    // Big lakes are always as high, also if water that was poured on one once stood higher.
    let is_lake = p.y == WATER_LEVEL;
    let is_pressed = above.is_opaque() && !is_lake && !is_part_full && p.y < blocks.levels[Padded::column(p) as usize];
    blocks.has_water(p) && !blocks.has_water(p + IVec3::Y) && !blocks.has_ice(p + IVec3::Y) && !is_pressed
}

/// How full a cell of water at the surface is.
fn fill(blocks: &Padded, p: IVec3) -> f32 {
    blocks.fills.get(&p).map_or(FULL, |&fill| f32::from(sixteenths(fill)) / 16.0)
}

/// Where the surface in a cell goes on in the column of another one beside it, at most a block higher or lower. Not if
/// it's a real step. It's the same from both sides.
fn goes_on(blocks: &Padded, p: IVec3, beside: IVec3) -> Option<IVec3> {
    if is_surface(blocks, beside) {
        return Some(beside);
    }
    let here = fill(blocks, p);
    [IVec3::Y, IVec3::NEG_Y].into_iter().find_map(|up| {
        let q = beside + up;
        // All the way between them, there's water in the higher one's column.
        let deep = blocks.has_water(if up.y > 0 { beside } else { p - IVec3::Y });
        let rise = up.y as f32 + fill(blocks, q) - here;
        (deep && is_surface(blocks, q) && rise.abs() < 0.5).then_some(q)
    })
}

/// How high the surface in a cell is at a corner, from the bottom of the cell. It slopes between cells. All those that it
/// goes on in around the corner agree on this, or there'd be cracks between them.
fn water_height(blocks: &Padded, p: IVec3, corner: IVec3) -> f32 {
    let (x, z) = (IVec3::X * corner.x, IVec3::Z * corner.z);
    // The columns around the corner, in order, and where the surface is in those that it goes on in.
    let columns = [p, p + x, p + x + z, p + z];
    let mut surfaces = [Some(p), None, None, None];
    // One way around, then the other.
    for (from, to) in [(0, 1), (1, 2), (2, 3), (0, 3), (3, 2), (2, 1)] {
        if let (Some(q), None) = (surfaces[from], surfaces[to]) {
            surfaces[to] = goes_on(blocks, q, columns[to].with_y(q.y));
        }
    }
    let (mut sum, mut count) = (0.0, 0.0);
    for (i, q) in surfaces.iter().enumerate().filter_map(|(i, q)| Some((i, (*q)?))) {
        let up = (q.y - p.y) as f32;
        sum += up + fill(blocks, q);
        count += 1.0;
        for beside in [(i + 1) % 4, (i + 3) % 4].map(|i| columns[i].with_y(q.y)) {
            if blocks.has_water(beside) && blocks.has_ice(beside + IVec3::Y) {
                // It's up against the ice over there.
                return up + 1.0 - UNDER_PIXELS;
            }
            let dry = !blocks.has_water(beside) && !blocks.has_ice(beside) && !blocks.get(beside).is_opaque();
            if dry && blocks.has_water(beside - IVec3::Y) && goes_on(blocks, q, beside).is_none() {
                // It runs over an edge.
                sum += up + 0.4 * fill(blocks, q);
                count += 1.0;
            }
        }
    }
    sum / count - UNDER_PIXELS
}

/// How much lower than whole pixels water is drawn, or it would flicker where a block that stands in it ends as high.
const UNDER_PIXELS: f32 = 0.004;

/// Whether what's right over a cell of water doesn't touch it everywhere, so that its surface shows between them.
fn has_gap_over(blocks: &Padded, p: IVec3) -> bool {
    let corners = [IVec3::new(-1, 0, -1), IVec3::new(1, 0, -1), IVec3::new(1, 0, 1), IVec3::new(-1, 0, 1)];
    is_surface(blocks, p) && corners.into_iter().any(|corner| water_height(blocks, p, corner) < 1.0 - UNDER_PIXELS)
}

fn add_block(mesh: &mut Mesh, blocks: &Padded, chunk: ChunkPos, p: IVec3, block: Block, buried: u8) {
    let origin = IVec3::new(chunk.x * SIZE, 0, chunk.z * SIZE);
    if block.is_thin_snow() {
        return add_layers(mesh, blocks, origin, p, block);
    }
    if block.is_cut() {
        return add_cut(mesh, blocks, origin, p, block, buried);
    }
    let before = mesh.solid.len();
    if buried > 0 {
        add_layers(mesh, blocks, origin, p, Block::of_snow(buried));
    }
    let start = mesh.solid.len();
    add_bare(mesh, blocks, chunk, p, block, buried);
    leave_out_doubled(&mut mesh.solid, before, start);
}

/// Leave out what would flicker of the faces from `start` on: where they're level with one of the snow or ice around them,
/// which are those from `before` to `start`. What's inside of it stays, for those who are down in loose snow.
fn leave_out_doubled(faces: &mut Vec<Vertex>, before: usize, start: usize) {
    if before == start {
        return;
    }
    // Which way a face looks, how far along that it is, and from and to how high.
    let place = |face: &[Vertex]| {
        let at: [Vec3; 4] = std::array::from_fn(|i| face[i].pos.into());
        let way = (at[2] - at[0]).cross(at[3] - at[1]).normalize_or_zero();
        let (low, high) = at.iter().fold((f32::MAX, f32::MIN), |(low, high), p| (low.min(p.y), high.max(p.y)));
        (way, at[0].dot(way), low, high)
    };
    let around: Vec<_> = faces[before..start].chunks(4).map(place).collect();
    let mut kept = start;
    for face in (start..faces.len()).step_by(4) {
        let mut corners: [Vertex; 4] = std::array::from_fn(|i| faces[face + i]);
        let (way, far, _, high) = place(&corners);
        let is_doubled = |&&(w, f, from, _): &&(Vec3, f32, f32, f32)| {
            way.dot(w) > 0.999 && (far - f).abs() < 1e-3 && (way.y != 0.0 || from < high)
        };
        if let Some(&(.., height)) = around.iter().find(is_doubled) {
            if high <= height {
                continue;
            }
            cut_off_below(&mut corners, height);
        }
        faces[kept..kept + 4].copy_from_slice(&corners);
        kept += 4;
    }
    faces.truncate(kept);
}

/// Leave out what's up to a height of an upright face.
fn cut_off_below(corners: &mut [Vertex; 4], height: f32) {
    let whole = *corners;
    for (i, corner) in corners.iter_mut().enumerate().filter(|(_, corner)| corner.pos[1] < height) {
        let beside = [whole[(i + 1) % 4], whole[(i + 3) % 4]];
        let is_over = |v: &&Vertex| v.pos[0] == corner.pos[0] && v.pos[2] == corner.pos[2] && v.pos[1] > height;
        let Some(over) = beside.iter().find(is_over) else { continue };
        let far = (height - corner.pos[1]) / (over.pos[1] - corner.pos[1]);
        let [(from, layer), (to, _)] = [*corner, *over].map(|v| textures::from_corner([v.tex[0], v.tex[1], v.tex[2]]));
        let uv = [0, 1].map(|i| (f32::from(from[i]) + (f32::from(to[i]) - f32::from(from[i])) * far).round() as u8);
        let [u, v, low] = textures::corner(uv, layer);
        (corner.pos[1], corner.tex) = (height, [u, v, low, corner.tex[3]]);
    }
}

/// A block without the snow around it.
fn add_bare(mesh: &mut Mesh, blocks: &Padded, chunk: ChunkPos, p: IVec3, block: Block, buried: u8) {
    let origin = IVec3::new(chunk.x * SIZE, 0, chunk.z * SIZE);
    let is_water = block.is_water();
    if let Some(torch) = block.torch() {
        return add_torch(mesh, blocks, origin, p, torch);
    }
    if block.is_campfire() {
        return add_campfire(mesh, blocks, origin, p, block);
    }
    if block.is_animal_bed() {
        return add_animal_bed(mesh, blocks, origin, p, block);
    }
    if let Some(eggs) = block.eggs() {
        let (base, light) = ((origin + p).as_vec3(), plain_light(blocks, p));
        let twigs = shape::nest().into_iter().map(|part| (part, textures::layer(block, 0)));
        let shells = shape::eggs(eggs, shape::NEST_FLOOR).map(|part| (part, textures::EGGSHELL));
        let parts: Vec<_> = if block.laid() == Some(Item::DragonEgg) {
            let ice = shape::dragon_nest().into_iter().map(|part| (part, textures::layer(block, 0)));
            ice.chain(shape::dragon_eggs(eggs).map(|part| (part, textures::DRAGON_EGGSHELL))).collect()
        } else {
            twigs.chain(shells).collect()
        };
        for (part, layer) in parts {
            add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
        }
        return;
    }
    if let Some(combs) = block.combs() {
        let (base, light) = ((origin + p).as_vec3(), plain_light(blocks, p));
        let (body, combs) =
            if block.is_beehive() { shape::beehive(combs) } else { shape::hive(combs, |to| blocks.get(p + to)) };
        let body = body.into_iter().map(|part| (part, textures::layer(block, 0)));
        for (part, layer) in body.chain(combs.into_iter().map(|part| (part, textures::COMB))) {
            add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
        }
        return;
    }
    if block == Block::SpiderEggs || block.cones().is_some() {
        return add_parts(mesh, blocks, origin, p, block, buried);
    }
    if block == Block::Web {
        return add_web(mesh, blocks, origin, p);
    }
    if block.has_cones() {
        let (base, light) = ((origin + p).as_vec3(), plain_light(blocks, p));
        for Part { min, max, .. } in shape::hanging_cones(origin + p, |to| blocks.get(p + to)) {
            // They hang where the leaves are, if those are round.
            let moved = rounded_at(blocks, p, ((min + max) / 2.0).with_y(max.y));
            add_box(&mut mesh.solid, min, max, textures::CONE, light, |p| base + p + moved);
        }
        // And the leaves that they're among.
        return add_block(mesh, blocks, chunk, p, block.without_cones(), 0);
    }
    if block.is_plant() {
        if let Some(layers) = block.snowy_grass() {
            add_layers(mesh, blocks, origin, p, Block::of_snow(layers));
        }
        if let Some(litter) = Litter::of(block, blocks.get(p - IVec3::Y), origin + p) {
            let layer = textures::layer(
                if matches!(block, Block::Pebbles | Block::LoneRock) { Block::Stone } else { block },
                0,
            );
            return add_litter(mesh, litter, layer, plain_light(blocks, p));
        }
        return add_cross(mesh, blocks, origin, p, block);
    }
    if block.is_door() {
        return add_door(mesh, blocks, origin, p, block);
    }
    if block.is_flap() {
        return add_flap(mesh, blocks, origin, p, block);
    }
    if let Some(trapdoor) = block.trapdoor() {
        return add_trapdoor(mesh, blocks, origin, p, block, trapdoor);
    }
    if let Some(door) = block.forge_door() {
        return add_forge_door(mesh, blocks, origin, p, door);
    }
    if let Some(bed) = block.bed() {
        return add_bed(mesh, blocks, origin, p, bed);
    }
    if block.is_crate() || block.is_chest() {
        let base = (origin + p).as_vec3();
        return crate_or_chest(&mut mesh.solid, block, plain_light(blocks, p), |p| base + p);
    }
    if block.has_slots() {
        let (base, light) = ((origin + p).as_vec3(), plain_light(blocks, p));
        let wood = block.wood().unwrap_or_default();
        let boards = if block.is_table() { 1 } else { shape::SHELF_BOARDS.len() };
        let layers = std::iter::repeat_n(textures::layer(wood.planks(), 0), boards)
            .chain(std::iter::repeat(textures::trim(wood)));
        for (part, layer) in shape::parts(block, origin + p, |to| blocks.get(p + to)).into_iter().zip(layers) {
            add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
        }
        return;
    }
    if let Some(sign) = block.sign() {
        let (base, light, wood) = ((origin + p).as_vec3(), plain_light(blocks, p), block.wood().unwrap_or_default());
        let (middle, turn) = shape::sign_board(sign);
        let place = |p| base + middle + turn * p;
        let (board, face) = (shape::SIGN_BOARD, shape::SIGN_FACE);
        add_box(&mut mesh.solid, -board, board, textures::trim(wood), light, place);
        add_box(&mut mesh.solid, -face.with_z(0.0), face, textures::sign_face(wood), light, place);
        if let Some(post) = shape::sign_post(sign) {
            add_box(&mut mesh.solid, post.min, post.max, textures::trim(wood), light, |p| base + p);
        }
        return;
    }
    if block == Block::Mill {
        return add_mill(mesh, blocks, origin, p);
    }
    if block.is_lantern() {
        return add_lantern(mesh, blocks, origin, p, block);
    }
    if block.is_heart() {
        return add_heart(mesh, blocks, origin, p, block);
    }
    if block.is_bone_heap() {
        return add_bone_heap(mesh, blocks, origin, p, block);
    }
    if block.ingots().is_some() {
        return add_ingots(mesh, blocks, origin, p, block);
    }
    if matches!(block.in_spruce(), Block::Rack | Block::Pot)
        || block.in_fence()
        || block.is_dug_out()
        || block == Block::Stump
        || block.is_roots()
        || block.is_low_ice()
        || block.is_ladder()
        || block.is_trophy()
        || block.is_chair()
    {
        return add_parts(mesh, blocks, origin, p, block, buried);
    }
    if block == Block::Rug {
        // Snow hides it.
        if buried == 0 {
            add_rug(mesh, blocks, origin, p);
        }
        return;
    }
    if let Some(axis) = block.rails() {
        return add_rails(mesh, blocks, origin, p, block, &Track::new(axis, |to| blocks.get(p + to)));
    }
    if block.turner().is_some() || block.in_engine() {
        // They're drawn by `turning.rs`.
        return;
    }
    if block.is_thin_log() {
        return add_thin_log(mesh, blocks, origin, p, block);
    }
    let dark = block == Block::Water
        && (0..p.y)
            .rev()
            .map(|y| p.with_y(y))
            .find(|&p| blocks.get(p) != Block::Water && blocks.around(p).is_none())
            .is_some_and(|p| blocks.get(p).darkens_water());
    for (out, right, up, face_light) in FACES {
        let front = blocks.get(p + out);
        let is_by_water = is_water && blocks.has_water(p + out);
        // Where it's a step down to other water, that's a bit lower than its block.
        let steps = is_water && out.y == 0 && is_surface(blocks, p + out) && !is_surface(blocks, p);
        // And where it runs over an edge, down to whatever is below that. If there's water under it, that has sides too.
        let falls = is_water && out.y == 0 && !is_by_water && !front.is_wall() && !blocks.has_ice(p + out);
        let lowest = if falls && !blocks.has_water(p - IVec3::Y) {
            (1..p.y).find(|&y| blocks.get(p + out - IVec3::Y * y) != Block::Air)
        } else {
            None
        };
        let into = lowest.filter(|&y| blocks.has_water(p + out - IVec3::Y * y));
        let hidden = hides(front, block);
        let shows_under = is_water && out.y > 0 && front.is_opaque() && has_gap_over(blocks, p);
        let in_pane = matches!(block, Block::Glass | Block::Lava) && front == block;
        if (hidden && !shows_under) || in_pane || (is_by_water && !steps) {
            continue;
        }
        // The surface goes on over there.
        let level = |p: IVec3, q: IVec3| is_surface(blocks, p) && goes_on(blocks, p, q).is_some();
        if is_water && out.y == 0 && ((steps && level(p + out, p)) || (falls && level(p, p + out))) {
            continue;
        }
        let axis = block.axis();
        let layer = match block {
            _ if dark => textures::DARK_WATER,
            _ => textures::running(block, (origin + p).dot(right), -(origin + p).dot(up))
                .unwrap_or_else(|| textures::layer(block, out.dot(axis))),
        };
        // The bark of a log on its side runs across the face.
        let across = right.abs() == axis;
        let center = (origin + p).as_vec3() + 0.5;
        if !is_water && blocks.is_by_cut(p + out, right, up) && !blocks.moves_in_wind(p, block) {
            // In quarters, as some may be behind a slab, and others not.
            for (a, b) in [(-1, -1), (1, -1), (1, 1), (-1, 1)] {
                let front = 2 * (p + out) + ((right * a + up * b - out + 1) >> 1);
                if blocks.is_in_cut(front) {
                    continue;
                }
                push_face(&mut mesh.solid, |r, u| {
                    let pos = center + out.as_vec3() * 0.5 + (right * (a + r) + up * (b + u)).as_vec3() * 0.25;
                    let lit = eighth_light(blocks, front, out, right * r, up * u).times(face_light);
                    let lit = if block.in_spruce() == Block::Window { shining(lit, blocks.light.get(p)) } else { lit };
                    let [a, b] = [a + r, -b - u].map(|n| (n + 2) as u8 * (GRID as u8 / 4));
                    lit.vertex(pos, if across { [b, a] } else { [a, b] }, layer)
                });
            }
            continue;
        }
        push_face(if is_water { &mut mesh.water } else { &mut mesh.solid }, |r, u| {
            let mut pos = center + (out + right * r + up * u).as_vec3() * 0.5;
            if is_needles(block) {
                pos += rounded(blocks, p + (out + right * r + up * u + 1) / 2);
            }
            let lit = if is_water {
                // The surface is a bit below the top of the block. Below it, water fills whole blocks.
                let corner = right * r + if out.y == 0 { out } else { up * u };
                let (is_top, is_bottom) = (pos.y > center.y, pos.y < center.y);
                if is_top && is_surface(blocks, p) {
                    pos.y = center.y - 0.5 + water_height(blocks, p, corner);
                }
                if is_bottom && steps {
                    pos.y = center.y - 0.5 + water_height(blocks, p + out, right * r - out);
                }
                if falls || steps {
                    // Not in the side of what it runs over or what stands in it, which would flicker.
                    pos += out.as_vec3() * 0.004;
                }
                if front == Block::Glass {
                    // Nor in the side of that.
                    pos -= out.as_vec3() * 0.004;
                }
                if is_bottom && let Some(down) = into {
                    pos.y -= down as f32 - water_height(blocks, p + out - IVec3::Y * down, right * r - out);
                }
                // There's no light in the block over it, only what gets under that.
                Lit { shade: face_light, level: blocks.light.get(if shows_under { p } else { p + out }) }
            } else {
                corner_light(blocks, p + out, out, right * r, up * u).times(face_light)
            };
            let lit = if block.in_spruce() == Block::Window { shining(lit, blocks.light.get(p)) } else { lit };
            let [a, b] = [pixels(r > 0), pixels(u < 0)];
            lit.vertex(pos, if across { [b, a] } else { [a, b] }, layer)
        });
    }
}

/// Whether it's the leaves of a pine, whose clumps are round.
fn is_needles(block: Block) -> bool {
    block.without_cones() == Block::PineLeaves
}

/// How far the outermost corners and edges of clumps of needles are moved inward, along each axis, in blocks.
const ROUNDED: f32 = 0.18;

/// How far a corner of clumps of needles is from where the corners of the blocks are, so that they look round. The same for all
/// blocks that meet there, so they never come apart. What's next to anything else stays.
fn rounded(blocks: &Padded, corner: IVec3) -> Vec3 {
    let (mut inward, mut count) = (Vec3::ZERO, 0);
    for i in 0..8 {
        let back = IVec3::new(i & 1, i >> 1 & 1, i >> 2);
        match blocks.get(corner - back) {
            Block::Air => {}
            block if is_needles(block) => {
                inward += 0.5 - back.as_vec3();
                count += 1;
            }
            _ => return Vec3::ZERO,
        }
    }
    // Corners the most, edges less, and flat sides not.
    inward * [0.0, 2.0 * ROUNDED, ROUNDED, 0.12, 0.0, 0.0, 0.0, 0.0, 0.0][count]
}

/// How far what's at some place in or on a block is moved with its corners.
fn rounded_at(blocks: &Padded, p: IVec3, at: Vec3) -> Vec3 {
    if !is_needles(blocks.get(p)) {
        return Vec3::ZERO;
    }
    let at = at.clamp(Vec3::ZERO, Vec3::ONE);
    let corners = (0..8).map(|i| IVec3::new(i & 1, i >> 1 & 1, i >> 2));
    let near = |to: IVec3| (1.0 - (to.as_vec3() - at).abs()).element_product();
    corners.map(|to| rounded(blocks, p + to) * near(to)).sum()
}

/// Add a face whose corners are lit differently, by how far right and up they are: -1 or 1.
fn push_face(out: &mut Vec<Vertex>, mut corner: impl FnMut(i32, i32) -> Vertex) {
    let mut corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| corner(r, u));
    // The face is split in two along the diagonal from the first corner;
    // the brighter diagonal keeps dark corners from smearing across.
    let light = |i: usize| {
        let Vertex { tex, level, .. } = corners[i];
        u32::from(tex[3]) * (u32::from(level[0]) + u32::from(level[1]))
    };
    if light(0) + light(2) < light(1) + light(3) {
        corners.rotate_left(1);
    }
    out.extend(corners);
}

/// How the face of a window is lit, if there's this much light in it: it shines through.
fn shining(lit: Lit, within: Level) -> Lit {
    Lit { shade: lit.shade.max(0.85), level: lit.level.with(within, f32::max) }
}

/// Where one end of a texture is: the first or the last.
fn pixels(last: bool) -> u8 {
    if last { GRID as u8 } else { 0 }
}

/// Snow that's a number of layers high.
fn add_layers(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let height = block.height();
    // Only what's above low ice, which is as wide: their sides would flicker.
    let around = blocks.get(p);
    let bottom = if around.is_low_ice() { around.height() } else { 0.0 };
    if height < bottom {
        return;
    }
    let half = Vec3::new(0.5, (height - bottom) / 2.0, 0.5);
    let center = (origin + p).as_vec3() + Vec3::Y * bottom + half;
    for (out, right, up, face_light) in FACES {
        let next = p + out;
        let front = blocks.get(next);
        let hidden = front.is_opaque() || (front.is_thin_snow() && front.height() >= height);
        // Where it's just as high as the ice, only its top is seen.
        if out == IVec3::NEG_Y || (out != IVec3::Y && (hidden || height == bottom)) {
            continue;
        }
        let lit = if out == IVec3::Y && height < 1.0 { p } else { next };
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let mut light = corner_light(blocks, lit, out, right * r, up * u);
            if lit == p && !blocks.get(next).blocks_light() {
                // The higher it is, the less what's beside it rises above it and shades it.
                let over = corner_light(blocks, next, out, right * r, up * u);
                light.shade += (over.shade - light.shade) * height;
            }
            light.times(face_light).vertex(
                center + half * (out + right * r + up * u).as_vec3(),
                [pixels(r > 0), pixels(u < 0)],
                textures::layer(block, out.y),
            )
        }));
    }
}

fn plain_light(blocks: &Padded, p: IVec3) -> Lit {
    Lit { shade: if blocks.sees_sky(p) { 1.0 } else { 0.62 }, level: blocks.light.get(p) }
}

/// Two upright pictures that cross, seen from both sides.
fn add_cross(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let at = origin + p;
    let base = at.as_vec3() + Vec3::new(0.5, 0.0, 0.5) + shape::plant_shift(block, at);
    let height = shape::plant_height(block);
    let lit = plain_light(blocks, p).times(0.95);
    let layer = match block.snowy_grass() {
        Some(_) => textures::snowy_grass(blocks.get(p + IVec3::Y)),
        None => textures::layer(block, 0),
    };
    if block.is_leafy() {
        // From above, they'd be no more than a cross.
        for (y, size) in [(0.18, 1.0f32), (0.34, 0.75)] {
            for up in [1.0, -1.0] {
                mesh.solid.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| {
                    let pos = base + Vec3::new(r * 0.5 * size, y, -u * up * 0.5 * size);
                    lit.times(0.66 + y).vertex(pos, [pixels(r > 0.0), pixels(u < 0.0)], textures::SHRUB_TOP)
                }));
            }
        }
    }
    for side in [Vec3::new(CROSS, 0.0, CROSS), Vec3::new(CROSS, 0.0, -CROSS)] {
        for side in [side, -side] {
            mesh.solid.extend([(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| {
                lit.vertex(base + side * r + Vec3::Y * u * height, [pixels(r > 0.0), pixels(u == 0.0)], layer)
            }));
        }
    }
}

/// Sheets of threads, across each other and to all sides of the cell.
fn add_web(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    let middle = (origin + p).as_vec3() + 0.5;
    let lit = plain_light(blocks, p).times(0.95);
    let layer = textures::layer(Block::Web, 0);
    let sheets = [
        (Vec3::new(0.5, 0.0, 0.5), Vec3::Y * 0.5),
        (Vec3::new(0.5, 0.0, -0.5), Vec3::Y * 0.5),
        (Vec3::new(0.5, 0.12, 0.0), Vec3::new(0.0, -0.12, 0.5)),
    ];
    for (right, up) in sheets {
        for right in [right, -right] {
            mesh.solid.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| {
                lit.vertex(middle + right * r + up * u, [pixels(r > 0.0), pixels(u < 0.0)], layer)
            }));
        }
    }
}

/// How bright scattered pieces are, in turn.
const PIECE_LIGHT: [f32; 4] = [0.92, 1.0, 1.0, 0.92];

/// Scattered rocks or sticks, cell by cell.
fn add_litter(mesh: &mut Mesh, litter: Litter, layer: u16, lit: Lit) {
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
                        let [u, v, layer] = textures::corner([r as u8, (GRID - row - u) as u8], layer);
                        Vertex {
                            pos: (litter.corner() + pos).to_array(),
                            tex: [u, v, layer, light],
                            level: lit.level.bytes(),
                        }
                    }));
                    from = to;
                }
            }
        }
    }
}

/// A trunk that doesn't fill its cell, or a limb, and what it reaches out with to those that end at its side.
fn add_thin_log(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let axis = block.axis();
    let is_hidden = |out: IVec3| {
        let next = blocks.get(p + out);
        out.dot(axis) != 0 && (next.is_thin_log() && next.axis() == axis || next.is_opaque())
    };
    let whole = [block.inset(), 1.0 - block.inset()];
    add_wood(mesh, blocks, origin, p, block, whole, is_hidden);
    for (side, log, arm) in shape::arms(block, |to| blocks.get(p + to)) {
        // Both of its ends are at other wood.
        add_wood(mesh, blocks, origin, p, log, [arm.min, arm.max], |out| out.abs() == side.abs());
    }
}

/// Thin wood from one corner to another in a cell, like that of a log, but for its hidden sides.
fn add_wood(
    mesh: &mut Mesh,
    blocks: &Padded,
    origin: IVec3,
    p: IVec3,
    log: Block,
    [min, max]: [Vec3; 2],
    is_hidden: impl Fn(IVec3) -> bool,
) {
    let light = plain_light(blocks, p);
    let axis = log.axis();
    let base = (origin + p).as_vec3();
    let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
    for (out, right, up, face_light) in FACES {
        if is_hidden(out) {
            continue;
        }
        let along = |dir: IVec3, last: bool| {
            let at = if last { max } else { min };
            (at.dot(dir.abs().as_vec3()) * GRID as f32) as u8
        };
        let layer = textures::layer(log, out.dot(axis));
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let [a, b] = [along(right, r > 0), along(up, u < 0)];
            // The bark of one on its side runs across the face.
            let uv = if right.abs() == axis { [b, a] } else { [a, b] };
            let pos = base + middle + half * (out + right * r + up * u).as_vec3();
            light.times(face_light).vertex(pos, uv, layer)
        }));
    }
}

/// Fences, gates, chairs, racks, casts, pots, stumps, ladders, trophies, mounds and low ice, with some snow on top if there's any around.
/// What's on racks and in casts is drawn by `crates.rs`.
fn add_parts(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block, buried: u8) {
    let base = (origin + p).as_vec3();
    let light = plain_light(blocks, p);
    let (layer, snow) = (textures::layer(block, 0), textures::layer(Block::Snow, 0));
    let parts = shape::parts(block, origin + p, |to| blocks.get(p + to));
    for Part { min, max, capped } in parts {
        for face in FACES {
            let uv = if block.is_brick_wall() { in_cell([min, max], face) } else { from_corner([min, max], face) };
            add_side(&mut mesh.solid, [min, max], face, layer, uv, light, |p| base + p);
        }
        if capped && buried > 0 && max.y > f32::from(buried) / 8.0 {
            let (min, max) = (min.with_y(max.y), max + Vec3::Y * shape::CAP);
            add_box(&mut mesh.solid, min, max, snow, light, |p| base + p);
        }
    }
}

fn add_rails(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block, track: &Track) {
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let [rails, wood] = [block, Block::SpruceLog].map(|block| textures::layer(block, 0));
    for Beam { middle, half, turn, is_rail } in shape::beams(track) {
        let layer = if is_rail { rails } else { wood };
        add_box(&mut mesh.solid, -half, half, layer, light, |p| base + middle + turn * p);
    }
}

/// A rug, lit like the floor under it, so that it doesn't show where one block of it ends.
fn add_rug(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    let base = (origin + p).as_vec3();
    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)]
        .map(|(x, z)| corner_light(blocks, p, IVec3::Y, IVec3::X * (2 * x - 1), IVec3::Z * (2 * z - 1)));
    let light = |at: Vec3| {
        let [north, south] = [0, 2].map(|i| corners[i].towards(corners[i + 1], at.x));
        north.towards(south, at.z)
    };
    for Part { min, max, .. } in shape::parts(Block::Rug, origin + p, |to| blocks.get(p + to)) {
        for face in FACES {
            let (out, right, up, face_light) = face;
            let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
            let side = middle + half * out.as_vec3();
            if out == IVec3::NEG_Y {
                continue;
            }
            let [(left, width), (top, height)] = in_cell([min, max], face);
            let layer = textures::running(Block::Rug, (origin + p).dot(right), -(origin + p).dot(up))
                .unwrap_or_else(|| textures::layer(Block::Rug, 0));
            push_face(&mut mesh.solid, |r, u| {
                let at = side + half * (right * r + up * u).as_vec3();
                let uv = [if r > 0 { width } else { left }, if u < 0 { height } else { top }];
                light(at).times(face_light).vertex(base + at, uv, layer)
            });
        }
    }
}

/// Bones, and the helmet on the skull if there's one.
fn add_bone_heap(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let (light, base) = (plain_light(blocks, p), (origin + p).as_vec3());
    let parts = shape::parts(block, origin + p, |to| blocks.get(p + to));
    let bones = parts.len() - if block == Block::BonesWithHelmet { shape::HELMET_PARTS } else { 0 };
    for (i, part) in parts.into_iter().enumerate() {
        let layer = match block {
            // It still smolders in the middle.
            Block::AshHeap if i + 1 == shape::ASHES => textures::EMBERS,
            Block::AshHeap if i >= shape::ASHES => textures::BURNT_BONES,
            _ if i < bones => textures::layer(block, 0),
            _ => textures::metal(Metal::Iron),
        };
        let light = if layer == textures::EMBERS { Lit { shade: 1.0, level: Level::FIRE } } else { light };
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
}

/// Their feet are darker than their tops, and each is a bit darker or lighter than those beside it, or a stack would look like one
/// lump.
fn add_ingots(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    const SHADES: [f32; 3] = [1.0, 0.92, 0.96];
    const FOOT: f32 = 0.72;
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let layer = textures::layer(block, 0);
    for (i, part) in shape::parts(block, origin + p, |to| blocks.get(p + to)).into_iter().enumerate() {
        let shade = SHADES[i / 2 % SHADES.len()] * if i % 2 == 0 { FOOT } else { 1.0 };
        add_box(&mut mesh.solid, part.min, part.max, layer, light.times(shade), |p| base + p);
    }
}

/// Two stones, the lower one darker, with a hole and a handle. If an axle drives it, all but the lower one is drawn by
/// `cogs.rs`, as that turns.
fn add_mill(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let [stone, wood] = [Block::Mill, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let is_driven = driven_from(Block::Mill, |to| blocks.get(p + to)).is_some();
    for (kind, part) in shape::mill(is_driven) {
        let (layer, shade) = match kind {
            MillPart::Lower => (stone, 0.75),
            _ if is_driven => continue,
            MillPart::Upper => (stone, 1.0),
            MillPart::Hole => (textures::CHAR, 1.0),
            MillPart::Wood | MillPart::Driven => (wood, 1.0),
        };
        add_box(&mut mesh.solid, part.min, part.max, layer, light.times(shade), |p| base + p);
    }
}

/// A frame of stone, and what shines in it, which is as bright as its light can be.
fn add_lantern(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let base = (origin + p).as_vec3();
    let frame = (textures::layer(block, 0), plain_light(blocks, p));
    let glow = match block {
        Block::PaleLantern => (textures::PALE_GLOW, Lit { shade: 1.0, level: Level::PALE }),
        _ => (textures::MOLTEN, Lit { shade: 1.0, level: Level::FIRE }),
    };
    for (i, part) in shape::pale_lantern().into_iter().enumerate() {
        let (layer, light) = if i == 0 { glow } else { frame };
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
}

/// Split rock, and what shines in it, or doesn't.
fn add_heart(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let (light, base) = (plain_light(blocks, p), (origin + p).as_vec3());
    let rock = (textures::layer(block, 0), light);
    let core = match block {
        Block::PaleHeart => (textures::PALE_GLOW, Lit { shade: 1.0, level: Level::PALE }),
        Block::EmberHeart => (textures::MOLTEN, Lit { shade: 1.0, level: Level::FIRE }),
        _ => (textures::CHAR, light),
    };
    for (i, part) in shape::heart().into_iter().enumerate() {
        let (layer, light) = if i < shape::HEART_CORE { core } else { rock };
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
}

/// Half of a bed: a board at its end, a frame and a blanket, and at the head, a mattress and a pillow.
fn add_bed(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, bed: Bed) {
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let wood = textures::layer(Block::Fence, 0);
    let layers = [wood, wood, textures::BLANKET, textures::STRAW, textures::LINEN];
    for (part, layer) in shape::bed(bed).into_iter().zip(layers) {
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
}

/// Straw between low boards.
fn add_animal_bed(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let layers = std::iter::once(textures::STRAW).chain(std::iter::repeat(textures::layer(Block::Fence, 0)));
    for (part, layer) in shape::animal_bed(block.large_bed()).into_iter().zip(layers) {
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
    for part in shape::eggs_on_straw(block.eggs().unwrap_or(0)) {
        add_box(&mut mesh.solid, part.min, part.max, textures::EGGSHELL, light, |p| base + p);
    }
}

/// A ring of stones, with logs that lean together in it. The flames are drawn by `flames.rs`.
fn add_campfire(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let light = plain_light(blocks, p);
    let at = origin + p;
    let middle = at.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let (stone, bark) = (textures::layer(Block::Stone, 0), textures::layer(Block::SpruceLog, 0));
    let ash = match block {
        Block::Campfire => textures::CHAR,
        Block::DyingCoals => textures::COALS,
        _ => textures::EMBERS,
    };
    let mut bed = |wide: f32, high: f32, turn: f32| {
        let turn = Mat3::from_rotation_y(turn);
        let (min, max) = (Vec3::new(-wide, high / 4.0, -wide), Vec3::new(wide, high, wide));
        add_box(&mut mesh.solid, min, max, ash, light, |p| middle + turn * p);
    };
    bed(0.27, 0.03, 0.4);
    bed(0.16, 0.08, 1.1);
    for (i, piece) in shape::fire_pieces(at).iter().enumerate() {
        let mut add = |from: f32, to: f32, wide: f32, layer: u16, lit: Lit| {
            let half = piece.half_width * wide;
            let (min, max) = (Vec3::Y * from - half, Vec3::Y * to + half);
            add_box(&mut mesh.solid, min, max, layer, lit, |p| middle + piece.place + piece.turn * p);
        };
        let between = |seed, from, to| shape::fire_random(at, piece.seed + seed, from, to);
        if !piece.is_log {
            add(piece.from, piece.to, 1.0, stone, light.times(between(5, 0.5, 0.8)));
        } else {
            // The upper end is burnt. Even once it's out, or the wood would be whole again.
            let burnt = piece.to * between(4, 0.35, 0.5);
            add(piece.from, burnt, 1.0, bark, light);
            let end = match block {
                _ if i % 2 == 1 => textures::CHAR,
                Block::Coals => textures::COALS,
                _ if block.has_flames() => textures::EMBERS,
                _ => textures::CHAR,
            };
            add(burnt, piece.to, 0.9, end, light);
        }
    }
}

/// A torch. Its flame is drawn by `flames.rs`.
fn add_torch(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, torch: Torch) {
    let (foot, turn) = shape::torch_pose(torch);
    let base = (origin + p).as_vec3() + foot;
    torch_boxes(&mut mesh.solid, torch.kind, torch.lit, plain_light(blocks, p), |p| base + turn * p);
}

/// A torch or a candle, from the middle of its bottom, upright.
pub fn torch_boxes(out: &mut Vec<Vertex>, kind: TorchKind, lit: bool, light: Lit, place: impl Fn(Vec3) -> Vec3) {
    let layers = match kind {
        TorchKind::Torch => [textures::layer(Block::SpruceLog, 0), textures::layer(Block::BirchLog, 0)],
        TorchKind::Candle => [textures::layer(Block::Candle, 0), textures::CHAR],
        TorchKind::Tallow => [textures::layer(Block::TallowCandle, 0), textures::CHAR],
    };
    for ((min, max), layer) in kind.parts().into_iter().zip(layers) {
        add_box(out, min, max, layer, light, &place);
    }
    // Its end glows.
    if lit {
        let (half, tip) = (kind.parts()[1].1.x * 0.8, kind.tip());
        let (min, max) = (Vec3::new(-half, tip, -half), Vec3::new(half, tip + 0.02, half));
        add_box(out, min, max, textures::EMBERS, light, &place);
    }
}

/// A crate or a chest, of its wood or of stone, from the corner of its cell.
pub fn crate_or_chest(out: &mut Vec<Vertex>, block: Block, light: Lit, place: impl Fn(Vec3) -> Vec3) {
    if block.is_iron_bound() {
        return iron_bound(out, block, light, place);
    }
    let wood = block.wood().unwrap_or_default();
    let (sides, trim) = if block.is_sturdy_store() {
        // Dark enough to tell it from plain stone, also as small as it is in a slot.
        (textures::layer(block, 0), (textures::layer(Block::Slate, 0), 0.6))
    } else {
        (textures::layer(wood.planks(), 0), (textures::trim(wood), 1.0))
    };
    if block.is_chest() {
        chest_boxes(out, sides, trim, light, place);
    } else {
        crate_boxes(out, sides, trim, light, place);
    }
}

/// A box from corner to corner, in pixels, with what it's of and how light that is.
type AddPixels<'a> = dyn FnMut([f32; 3], [f32; 3], u16, f32) + 'a;

/// A plate 1 pixel thick on the front and the back of a block, and if it's `around`, also on both other sides, without the
/// corners, which those have already: how far across it is, and how high.
fn plate(add: &mut AddPixels, across: (f32, f32), up: (f32, f32), around: bool, (layer, by): (u16, f32)) {
    for (near, far) in [(0.0, 1.0), (15.0, 16.0)] {
        add([across.0, up.0, near], [across.1, up.1, far], layer, by);
        let (from, to) = (across.0.max(1.0), across.1.min(15.0));
        if around && from < to {
            add([near, up.0, from], [far, up.1, to], layer, by);
        }
    }
}

/// The same, of wood with thin iron around it, and rivets in that.
fn iron_bound(out: &mut Vec<Vertex>, block: Block, light: Lit, place: impl Fn(Vec3) -> Vec3) {
    // By the light of a torch, that of iron looks like wood.
    let (wood, metal) = (textures::layer(block, 0), textures::metal(Metal::Steel));
    let (iron, rivet) = ((metal, 0.38), (metal, 0.75));
    if !block.is_chest() {
        crate_boxes(out, wood, iron, light, &place);
    }
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16, by: f32| {
        add_box(out, Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL, layer, light.times(by), &place);
    };
    if !block.is_chest() {
        // Bands between the posts, with a rivet at each end.
        for up in [(1.0, 2.0), (13.0, 14.0)] {
            plate(&mut add, (3.0, 13.0), up, true, iron);
            plate(&mut add, (2.0, 3.0), up, true, rivet);
            plate(&mut add, (13.0, 14.0), up, true, rivet);
        }
        return;
    }
    chest_box(&mut add, wood, iron);
    // All iron is around that: on the edges, along the bottoms of the box and the lid, and two straps.
    for (bottom, top) in [(0.0, 10.0), (11.0, 16.0)] {
        plate(&mut add, (0.0, 2.0), (bottom, top), true, iron);
        plate(&mut add, (14.0, 16.0), (bottom, top), true, iron);
        plate(&mut add, (2.0, 14.0), (bottom, bottom + 1.0), true, iron);
    }
    for (x, z) in [(1.0, 1.0), (1.0, 14.0), (14.0, 1.0), (14.0, 14.0)] {
        add([x, 15.0, z], [x + 1.0, 16.0, z + 1.0], iron.0, iron.1);
    }
    for x in [4.0, 11.0] {
        let across = (x, x + 1.0);
        for (from, to, look) in [
            (1.0, 2.0, iron),
            (2.0, 3.0, rivet),
            (3.0, 7.0, iron),
            (7.0, 8.0, rivet),
            (8.0, 10.0, iron),
            (12.0, 13.0, iron),
            (13.0, 14.0, rivet),
            (14.0, 16.0, iron),
        ] {
            plate(&mut add, across, (from, to), false, look);
        }
        for (from, to, (layer, by)) in
            [(1.0, 3.0, iron), (3.0, 4.0, rivet), (4.0, 12.0, iron), (12.0, 13.0, rivet), (13.0, 15.0, iron)]
        {
            add([across.0, 15.0, from], [across.1, 16.0, to], layer, by);
        }
    }
    // The lock, around its keyhole. It hangs from the band of the lid.
    let lock = (metal, 0.55);
    for (across, up, look) in [
        ((6.0, 10.0), (7.0, 8.0), lock),
        ((6.0, 7.0), (8.0, 9.0), lock),
        ((7.0, 9.0), (8.0, 9.0), (metal, 0.08)),
        ((9.0, 10.0), (8.0, 9.0), lock),
        ((6.0, 10.0), (9.0, 11.0), lock),
    ] {
        plate(&mut add, across, up, false, look);
    }
}

/// The box of a chest, the gap under its lid, and the lid, a pixel in from the sides of the block and its top.
fn chest_box(add: &mut AddPixels, sides: u16, (dark, shade): (u16, f32)) {
    add([1.0, 0.0, 1.0], [15.0, 10.0, 15.0], sides, 0.9);
    add([2.0, 10.0, 2.0], [14.0, 11.0, 14.0], dark, 0.4 * shade);
    add([1.0, 11.0, 1.0], [15.0, 15.0, 15.0], sides, 1.0);
}

/// A box with a rim around the top: what its sides are of, and then its posts, with how light those are. What's in it
/// is drawn by `crates.rs`.
fn crate_boxes(
    out: &mut Vec<Vertex>,
    sides: u16,
    (posts, shade): (u16, f32),
    light: Lit,
    place: impl Fn(Vec3) -> Vec3,
) {
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16, by: f32| {
        add_box(out, Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL, layer, light.times(by), &place);
    };
    let bottom = crates::BOTTOM / PIXEL;
    add([2.0, bottom - 4.0, 2.0], [14.0, bottom, 14.0], sides, 0.75);
    for (from, to) in [(1.0, 2.0), (14.0, 15.0)] {
        add([from, 0.0, 2.0], [to, 15.0, 14.0], sides, 1.0);
        add([2.0, 0.0, from], [14.0, 15.0, to], sides, 1.0);
    }
    for (x, z) in [(0.0, 0.0), (0.0, 14.0), (14.0, 0.0), (14.0, 14.0)] {
        add([x, 0.0, z], [x + 2.0, 16.0, z + 2.0], posts, 1.1 * shade);
    }
}

/// A closed box with a lid, two straps around it, and a knob on either side: what the box is of, and then
/// the rest, with how light that is.
fn chest_boxes(out: &mut Vec<Vertex>, sides: u16, (dark, shade): (u16, f32), light: Lit, place: impl Fn(Vec3) -> Vec3) {
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16, by: f32| {
        add_box(out, Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL, layer, light.times(by), &place);
    };
    chest_box(&mut add, sides, (dark, shade));
    for x in [3.0, 11.0] {
        let across = (x, x + 2.0);
        plate(&mut add, across, (0.0, 10.0), false, (dark, shade));
        plate(&mut add, across, (11.0, 16.0), false, (dark, shade));
        add([across.0, 15.0, 1.0], [across.1, 16.0, 15.0], dark, shade);
    }
    plate(&mut add, (7.0, 9.0), (8.0, 12.0), false, (dark, 1.2 * shade));
}

/// Something straight from one point to another, this far to each side of the line between them.
pub fn add_beam(
    out: &mut Vec<Vertex>,
    a: Vec3,
    b: Vec3,
    thick: f32,
    layer: u16,
    lit: Lit,
    place: impl Fn(Vec3) -> Vec3,
) {
    let turn = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z));
    let half = Vec3::new(thick, thick, a.distance(b) / 2.0);
    add_box(out, -half, half, layer, lit, |p| place((a + b) / 2.0 + turn * p));
}

/// For each of `FACES`, which of a box's corners are its own, as a bit for each axis along which it's the far one.
const CORNERS: [[usize; 4]; FACES.len()] = {
    const fn far(face: Face, right: i32, up: i32) -> usize {
        let (out, across, along, _) = face;
        let x = out.x + across.x * right + along.x * up;
        let y = out.y + across.y * right + along.y * up;
        let z = out.z + across.z * right + along.z * up;
        (x > 0) as usize | ((y > 0) as usize) << 1 | ((z > 0) as usize) << 2
    }
    let mut all = [[0; 4]; FACES.len()];
    let mut i = 0;
    while i < FACES.len() {
        all[i] = [far(FACES[i], -1, -1), far(FACES[i], 1, -1), far(FACES[i], 1, 1), far(FACES[i], -1, 1)];
        i += 1;
    }
    all
};

/// A box from corner to corner, put in the world by `place`.
pub fn add_box(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer: u16, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    // Animals are made of thousands of these in every frame, so whatever is the same for several corners is found once.
    let corners: [[f32; 3]; 8] = std::array::from_fn(|i| {
        let pick = |axis: usize| if i >> axis & 1 == 1 { max[axis] } else { min[axis] };
        place(Vec3::new(pick(0), pick(1), pick(2))).to_array()
    });
    let pixels = ((max - min) * 16.0).round().clamp(Vec3::ONE, Vec3::splat(16.0)).to_array().map(|pixels| pixels as u8);
    let level = lit.level.bytes();
    // Along x, y and z: which of those are across each face, and up it.
    const ALONG: [[usize; 2]; FACES.len()] = [[0, 2], [0, 2], [2, 1], [2, 1], [0, 1], [0, 1]];
    let mut all = [Vertex { pos: [0.0; 3], tex: [0; 4], level }; 4 * FACES.len()];
    for (face, four) in all.chunks_exact_mut(4).enumerate() {
        let light = (lit.shade * FACES[face].3 * 255.0) as u8;
        let [width, height] = ALONG[face].map(|axis| pixels[axis]);
        let uvs = [[0, height], [width, height], [width, 0], [0, 0]];
        for ((vertex, corner), uv) in four.iter_mut().zip(CORNERS[face]).zip(uvs) {
            let [u, v, layer] = textures::corner(uv, layer);
            (vertex.pos, vertex.tex) = (corners[corner], [u, v, layer, light]);
        }
    }
    out.extend_from_slice(&all);
}

/// The same, as a piece of an upright log: bark, with all of the log's end on both ends.
pub fn add_log(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, log: Block, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    for face in FACES {
        let (up, pixels) = match face.0.y {
            0 => (0, from_corner([min, max], face)),
            y => (y, [(0, 16); 2]),
        };
        add_side(out, [min, max], face, textures::layer(log, up), pixels, lit, &place);
    }
}

/// The pixels of a texture that are on a face of a box, across and down: from its corner.
fn from_corner([min, max]: [Vec3; 2], (_, right, up, _): Face) -> [(u8, u8); 2] {
    [right, up].map(|along| (0, (((max - min) * along.as_vec3()).length() * 16.0).round().clamp(1.0, 16.0) as u8))
}

/// Or those that would be there on a whole block, so that they go on from one part to the next, like rows of bricks.
fn in_cell(corners: [Vec3; 2], (_, right, up, _): Face) -> [(u8, u8); 2] {
    [right, -up].map(|along| {
        let [a, b] = corners.map(|p| (((p - 0.5).dot(along.as_vec3()) + 0.5) * 16.0).round().clamp(0.0, 16.0) as u8);
        (a.min(b), a.max(b))
    })
}

/// One of the faces of such a box, with those pixels of its texture.
fn add_side(
    out: &mut Vec<Vertex>,
    [min, max]: [Vec3; 2],
    (face, right, up, face_light): Face,
    layer: u16,
    [(left, width), (top, height)]: [(u8, u8); 2],
    lit: Lit,
    place: impl Fn(Vec3) -> Vec3,
) {
    let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
    out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
        let pos = place(center + half * (face + right * r + up * u).as_vec3());
        let uv = [if r > 0 { width } else { left }, if u < 0 { height } else { top }];
        lit.times(face_light).vertex(pos, uv, layer)
    }));
}

/// The top of stairs of shingles or thatch is turned so that its rows lie across the roof, with their lower ends down the
/// slope.
fn along_slope(block: Block, face: Face) -> Face {
    match block.stairs().filter(|_| face.0 == IVec3::Y && block.is_roofing()) {
        Some(stairs) => (face.0, stairs.way.cross(IVec3::Y), stairs.way, face.3),
        None => face,
    }
}

/// Stairs or a slab, with snow on their steps if there's any.
fn add_cut(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block, buried: u8) {
    let base = (origin + p).as_vec3();
    // In eighths, so that each is lit by what's around it.
    let filled = blocks.light.filled(p, block);
    for at in (0..8).map(|i| IVec3::new(i & 1, i >> 1 & 1, i >> 2)).filter(|&at| filled & eighth(at) != 0) {
        let center = at.as_vec3() / 2.0 + 0.25;
        for face in FACES {
            let face = along_slope(block, face);
            let (out, right, up, face_light) = face;
            let front = 2 * p + at + out;
            let is_inside = cell_of(front) == p;
            let in_snow = is_inside && out == IVec3::Y && buried > 4;
            if in_snow || blocks.is_in_cut(front) || (!is_inside && blocks.get(p + out).is_opaque()) {
                continue;
            }
            let layer = Some(block)
                .filter(|b| b.is_slab() || b.is_roofing())
                .and_then(|b| textures::running(b.whole(), (origin + p).dot(right), -(origin + p).dot(up)))
                .unwrap_or_else(|| textures::layer(block, 0));
            let [(left, width), (top, height)] = in_cell([center - 0.25, center + 0.25], face);
            push_face(&mut mesh.solid, |r, u| {
                let pos = base + center + (out + right * r + up * u).as_vec3() * 0.25;
                let lit = eighth_light(blocks, front, out, right * r, up * u).times(face_light);
                let uv = [if r > 0 { width } else { left }, if u < 0 { height } else { top }];
                lit.vertex(pos, uv, layer)
            });
        }
    }

    let mut snow = Vec::new();
    let top = f32::from(buried) / 8.0;
    if let Some(stairs) = block.stairs() {
        let steps = Steps::new(stairs, |to| blocks.get(p + to));
        if buried > 0 && blocks.get(p + IVec3::Y) == Block::Air {
            let capped = steps.parts().into_iter().flatten().filter(|part| part.capped);
            snow.extend(capped.map(|part| (part.min.with_y(1.0), part.max + Vec3::Y * shape::CAP)));
        }
        let lies = steps.open().filter(|open| !stairs.upside_down && top > open.min.y);
        snow.extend(lies.map(|open| (open.min, open.max.with_y(top))));
    } else if top > 0.5 {
        snow.push((Vec3::Y * 0.5, Vec3::new(1.0, top, 1.0)));
    }
    for (min, max) in snow {
        let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
        for face in FACES.into_iter().filter(|face| face.0 != IVec3::NEG_Y) {
            let (out, right, up, face_light) = face;
            let at_edge = (center + half * out.as_vec3() - 0.5).dot(out.as_vec3()) == 0.5;
            if at_edge && blocks.get(p + out).is_opaque() {
                continue;
            }
            let [(left, width), (top, height)] = in_cell([min, max], face);
            push_face(&mut mesh.solid, |r, u| {
                let pos = center + half * (out + right * r + up * u).as_vec3();
                // The eighth that this corner of it faces.
                let beside = (right * r + up * u).with_y(0).as_vec3();
                let mut front = pos - 0.25 * beside + 0.25 * out.with_y(0).as_vec3();
                front.y = if out.y > 0 { max.y } else { center.y };
                let front = 2 * p + (front * 2.0).floor().as_ivec3();
                let lit = eighth_light(blocks, front, out, right * r, up * u).times(face_light);
                let layer = textures::layer(Block::Snow, out.y);
                lit.vertex(base + pos, [if r > 0 { width } else { left }, if u < 0 { height } else { top }], layer)
            });
        }
    }
}

/// Half of a door in its frame: boards held together by ledges, with a latch. An open one is swung
/// against a side of the frame.
fn add_door(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let hung = Hung::new(block, |to| blocks.get(p + to));
    let Hung { open, is_top, has_top, out, .. } = hung;
    let base = (origin + p).as_vec3();
    // There's no light in a closed door, so each half of its thickness is lit from that side.
    let light = |at: IVec3, front: bool| match open {
        true => plain_light(blocks, at),
        false => plain_light(blocks, if front { at + out } else { at - out }),
    };
    let (boards, iron) = (textures::layer(block, 0), textures::CHAR);
    let wood = textures::layer(Block::Planks, 0);

    let (bottom, top) = hung.bottom_and_top();
    for front in [false, true] {
        let lit = light(p, front).times(0.62);
        for part in hung.frame(if front { (0.5, 1.0) } else { (0.0, 0.5) }) {
            add_box(&mut mesh.solid, part.min, part.max, boards, lit, |p| base + p);
        }
    }

    // The leaf, as if it were closed: how far from the hinges, up, and out from the middle of the boards, in pixels.
    let leaf = mesh.solid.len();
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16, lit: Lit| {
        let part = hung.place_on_leaf(Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL);
        add_box(&mut mesh.solid, part.min, part.max, layer, lit, |p| base + p);
    };
    const THICK: f32 = shape::LEAF / PIXEL;
    const WIDE: f32 = shape::LEAF_WIDE / PIXEL;
    const LEDGE: f32 = THICK + shape::LEDGE / PIXEL;
    for front in [false, true] {
        let lit = light(p, front);
        // Out from the middle, on this side.
        let z = |from: f32, to: f32| if front { (from, to) } else { (-to, -from) };
        let (a, b) = z(0.0, THICK);
        add([0.0, bottom / PIXEL, a], [WIDE, top / PIXEL, b], boards, lit);
        // A ledge, with a strap from the hinge let into it.
        let (a, b) = z(THICK, LEDGE);
        let y = if is_top { 10.0 } else { 2.0 };
        for (from, up) in [(1.0, 0.0), (6.0, 1.0), (1.0, 2.0)] {
            add([from, y + up, a], [WIDE - 1.0, y + up + 1.0, b], wood, lit.times(0.75));
        }
        add([0.0, y + 1.0, a], [6.0, y + 2.0, b], iron, lit);
        // The latch is at the height of a hand.
        if !is_top {
            let y = if has_top { 13.0 } else { 8.0 };
            add([11.0, y, a], [13.0, y + 2.0, b], iron, lit);
            // There's no room for it between an open one and the frame.
            if front || !open {
                let (c, d) = z(LEDGE, LEDGE + 1.0);
                add([12.0, y, c], [13.0, y + 1.0, d], iron, lit);
            }
        }
    }
    mesh.solid[leaf..].iter_mut().for_each(|vertex| vertex.tex[1] |= SWINGS);
}

/// Strips of hide that hang in a hole through a wall of planks.
fn add_flap(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let flap = Flap::new(|to| blocks.get(p + to));
    let (base, out) = ((origin + p).as_vec3(), flap.out());
    let wood = textures::trim(block.wood().unwrap_or_default());
    // No light gets through, so each half of its thickness is lit from that side.
    let light = |front: bool| plain_light(blocks, if front { p + out } else { p - out });
    for (part, front) in flap.frame().into_iter().flat_map(|part| [(part, false), (part, true)]) {
        let half = out.as_vec3() * 0.5;
        let (min, max) = if front { (part.min + half, part.max) } else { (part.min, part.max - half) };
        for face in FACES {
            // The halves meet in the middle.
            if face.0 == if front { -out } else { out } {
                continue;
            }
            // It's darker in the hole.
            let lit = light(front).times(if face.0.abs() == out { 1.0 } else { 0.62 });
            add_side(&mut mesh.solid, [min, max], face, wood, from_corner([min, max], face), lit, |p| base + p);
        }
    }
    for part in flap.strips() {
        for face in FACES {
            let lit = light((face.0 * out).element_sum() > 0).times(0.85);
            let pixels = from_corner([part.min, part.max], face);
            add_side(&mut mesh.solid, [part.min, part.max], face, textures::STRIP, pixels, lit, |p| base + p);
        }
    }
}

/// The door of a forge. Its front is towards whoever put it there, and has a hatch in it, which swings in.
fn add_forge_door(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, door: ForgeDoor) {
    let base = (origin + p).as_vec3();
    let clay = textures::layer(Block::Clay, 0);
    if !door.open {
        for face in FACES.into_iter().filter(|face| !blocks.get(p + face.0).is_opaque()) {
            let layer = if face.0 == -door.back { textures::FORGE_DOOR_FRONT } else { clay };
            let (whole, light) = ([Vec3::ZERO, Vec3::ONE], plain_light(blocks, p + face.0));
            add_side(&mut mesh.solid, whole, face, layer, from_corner(whole, face), light, |p| base + p);
        }
        return;
    }
    let light = plain_light(blocks, p);
    for (i, part) in door.parts().into_iter().enumerate() {
        let layer = if i == 0 { textures::EARTHENWARE } else { clay };
        add_box(&mut mesh.solid, part.min, part.max, layer, light, |p| base + p);
    }
}

/// Boards in a frame, held together from below, with hinges and a ring to pull it up by.
fn add_trapdoor(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block, trapdoor: Trapdoor) {
    let base = (origin + p).as_vec3();
    let wood = block.wood().unwrap_or_default();
    let (boards, frame, iron) = (textures::layer(block, 0), textures::trim(wood), textures::CHAR);
    // What's over a shut one doesn't light what's under it.
    let (over, under) = (plain_light(blocks, p + IVec3::Y), plain_light(blocks, p));
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16| {
        let Part { min, max, .. } = trapdoor.place(Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL);
        for face in FACES {
            let lit = if face.0 == IVec3::Y && !trapdoor.open { over } else { under };
            add_side(&mut mesh.solid, [min, max], face, layer, from_corner([min, max], face), lit, |p| base + p);
        }
    };
    // From the hinges, down from the top, and to the side, in pixels. The boards are a bit deeper than the rim, on both sides.
    const THICK: f32 = LID / PIXEL;
    for (from, to) in [(0.0, 2.0), (14.0, 16.0)] {
        add([from, 0.0, 0.0], [to, THICK, 16.0], frame);
        add([2.0, 0.0, from], [14.0, THICK, to], frame);
    }
    add([2.0, 1.0, 2.0], [14.0, THICK - 1.0, 14.0], boards);
    for (top, bottom) in [(0.0, 1.0), (THICK - 1.0, THICK)] {
        for side in [4.0, 11.0] {
            add([2.0, top, side], [8.0, bottom, side + 1.0], iron);
        }
        add([11.0, top, 7.0], [13.0, bottom, 9.0], iron);
    }
}

/// How the corner of a face is lit, from the four cells in front that meet
/// there: darker in crevices and under cover. `out` is which way it faces.
fn corner_light(blocks: &Padded, front: IVec3, out: IVec3, side_a: IVec3, side_b: IVec3) -> Lit {
    let cells = [front, front + side_a, front + side_b, front + side_a + side_b];
    if blocks.light.has_cut && cells.iter().any(|&c| light::is_cut(blocks.get(c))) {
        return eighth_light(blocks, 2 * front + ((side_a + side_b - out + 1) >> 1), out, side_a, side_b);
    }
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
    let (mut sum, mut count) = (Level::DARK, 0.0);
    for (i, &cell) in cells.iter().enumerate() {
        if i == 0 || (connected[i] && (i < 3 || connected[1] || connected[2])) {
            sum = sum.with(falling_on(blocks, cell, out), |a, b| a + b);
            count += 1.0;
        }
    }
    Lit { shade, level: sum.with(sum, |all, _| all / count) }
}

/// The same for a quarter of a face, which `front` is the eighth of a cell in front of. It's the corner on these two
/// sides of it. Next to nothing but whole cells, it's as `corner_light` would have it there.
fn eighth_light(blocks: &Padded, front: IVec3, out: IVec3, side_a: IVec3, side_b: IVec3) -> Lit {
    let cell = cell_of(front);
    // As far around the corner as whole cells would be.
    let around: [IVec3; 16] =
        std::array::from_fn(|i| front + side_a * (i as i32 % 4 - 1) + side_b * (i as i32 / 4 - 1));
    if !around.iter().any(|&at| light::is_cut(blocks.get(cell_of(at)))) {
        for (along, other, is_a) in [(side_a, side_b, true), (side_b, side_a, false)] {
            // Halfway between two corners of the cell.
            if cell_of(front + along) == cell {
                let corner = |front: IVec3, along: IVec3| {
                    let (a, b) = if is_a { (along, other) } else { (other, along) };
                    eighth_light(blocks, front, out, a, b)
                };
                return corner(front + along, along).between(corner(front, -along));
            }
        }
        return corner_light(blocks, cell, out, side_a, side_b);
    }
    let in_leaves = blocks.get(cell).is_leaves();
    let (mut solid, mut closed, mut open) = (0u16, 0u16, 0);
    for (i, &at) in around.iter().enumerate() {
        let block = blocks.get(cell_of(at));
        // What's in leaves isn't shaded by those.
        let is_solid =
            blocks.light.filled(cell_of(at), block) & eighth(at & 1) != 0 && !(in_leaves && cell_of(at) == cell);
        solid |= u16::from(is_solid) << i;
        closed |= u16::from(is_solid && !(in_leaves && block.is_leaves())) << i;
        open += i32::from(blocks.eighth_sees_sky(at));
    }
    // What light gets to this one through: not between two sides that meet.
    let mut reached = 1u16 << 5;
    loop {
        let beside = (reached & 0x7777) << 1 | (reached & 0xeeee) >> 1 | reached << 4 | reached >> 4;
        let next = reached | (beside & !closed);
        if next == reached {
            break;
        }
        reached = next;
    }
    let blocked = (solid | !reached).count_ones() as f32 / 4.0;
    let shade = (1.0 - 0.17 * blocked.min(3.0)) * (0.62 + 0.38 * open as f32 / 16.0);
    let (mut sum, count) = (Level::DARK, reached.count_ones() as f32);
    for (_, &at) in around.iter().enumerate().filter(|(i, _)| reached & 1 << i != 0) {
        sum = sum.with(falling_on(blocks, cell_of(at), out), |a, b| a + b);
    }
    Lit { shade, level: sum.with(sum, |all, _| all / count) }
}

/// How much of the light in a cell falls on a wall that faces `out` into it. Of firelight and pale light, it's little if
/// that comes from behind the wall, as it does next to a doorway.
fn falling_on(blocks: &Padded, cell: IVec3, out: IVec3) -> Level {
    let level = blocks.light.get(cell);
    // The floor and ceiling get it from all around.
    if out.y != 0 || level.fire.max(level.pale) == 0.0 {
        return level;
    }
    let next = blocks.light.get(cell + out);
    let facing = |here: f32, ahead: f32| {
        // There's none ahead if there's a block.
        if ahead == 0.0 {
            return here;
        }
        // So bright, it's right there: a torch on that wall.
        let least = 0.45 + 0.55 * ((here - 0.5) / 0.35).clamp(0.0, 1.0);
        here * ((ahead - here) * 12.0 + 0.75).clamp(least, 1.0)
    };
    Level { fire: facing(level.fire, next.fire), pale: facing(level.pale, next.pale), ..level }
}

/// Where something is that goes back and forth, -1 to 1, after so many seconds, this quickly. It's as smooth in old worlds,
/// where an `f32` can't tell one frame's time from the next one's.
pub fn wave(time: f64, quickness: f32, start: f32) -> f32 {
    (time * f64::from(quickness) + f64::from(start)).sin() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use std::sync::LazyLock;
    use taiga_sim::block::Stairs;
    use taiga_sim::chunk::all_columns;
    use taiga_sim::hash::HashMap;
    use taiga_sim::shape::in_snow;
    use taiga_sim::water::kept;

    const P: IVec3 = IVec3::splat(8);
    /// It takes long to make.
    static AIR: LazyLock<Arc<Chunk>> = LazyLock::new(Default::default);

    #[test]
    fn nothing_is_drawn_of_what_is_walled_in() {
        let mut blocks = Padded::of_column(P, [Block::Stone; 3]);
        for (out, ..) in FACES {
            blocks.blocks[(Padded::column(P + out) * HEIGHT + P.y + out.y) as usize] = Block::Stone;
        }
        for &block in Block::ALL {
            if !blocks.is_walled_in(P, block) {
                continue;
            }
            blocks.blocks[(Padded::column(P) * HEIGHT + P.y) as usize] = block;
            let mut mesh = Mesh { solid: Vec::new(), water: Vec::new(), light: ChunkLight::default() };
            add_block(&mut mesh, &blocks, ChunkPos::new(0, 0), P, block, 0);
            assert!(!block.holds_water(), "{block:?} may have ice around it");
            assert!(mesh.solid.is_empty() && mesh.water.is_empty(), "{block:?}");
        }
    }

    /// What's drawn of a block that's at `P`.
    fn drawn(block: Block, around: &[(IVec3, Block)], buried: u8) -> Vec<Vertex> {
        let mut chunk = Chunk::default();
        chunk.set(P.x, P.y, P.z, block);
        for &(to, block) in around {
            let p = P + to;
            chunk.set(p.x, p.y, p.z, block);
        }
        let air = &*AIR;
        let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
        chunks[4] = Arc::new(chunk);
        let pos = ChunkPos::new(0, 0);
        let around = Neighborhood {
            pos,
            chunks,
            buried: Places::default(),
            fills: Places::default(),
            stripped: PlaceSet::default(),
        };
        let blocks = Padded::new(&around, Light::unlit(&around.chunks));
        let mut mesh = Mesh { solid: Vec::new(), water: Vec::new(), light: blocks.light.middle() };
        add_block(&mut mesh, &blocks, pos, P, block, buried);
        mesh.solid
    }

    /// What's seen of a block, from its corner: the corners of every filled pixel.
    fn seen(block: Block, around: &[(IVec3, Block)], buried: u8) -> Vec<Vec3> {
        let mut points = Vec::new();
        for face in drawn(block, around, buried).chunks_exact(4) {
            let picture = |i: usize| textures::from_corner([face[i].tex[0], face[i].tex[1], face[i].tex[2]]);
            let corner = |i: usize| {
                let [u, v] = picture(i).0;
                (Vec3::from(face[i].pos) - P.as_vec3(), [u, v & (SWAYS - 1)].map(f32::from))
            };
            let [(start, uv), (right, uv_right), (up, uv_up)] = [corner(0), corner(1), corner(3)];
            let pos = |r: f32, u: f32| start + (right - start) * r + (up - start) * u;
            let texel = |i: usize, r: f32, u: f32| uv[i] + (uv_right[i] - uv[i]) * r + (uv_up[i] - uv[i]) * u;
            // Pixels beside each other share corners.
            let mut corners = [[false; 17]; 17];
            for (r, u) in (0..16).flat_map(|r| (0..16).map(move |u| (r, u))) {
                let middle = |i: usize| (i as f32 + 0.5) / 16.0;
                let (x, y) = (texel(0, middle(r), middle(u)), texel(1, middle(r), middle(u)));
                if textures::is_seen(picture(0).1, x as i32, y as i32) {
                    [(r, u), (r + 1, u), (r, u + 1), (r + 1, u + 1)]
                        .into_iter()
                        .for_each(|(r, u)| corners[r][u] = true);
                }
            }
            let all = (0..17).flat_map(|r| (0..17).map(move |u| (r, u)));
            points.extend(all.filter(|&(r, u)| corners[r][u]).map(|(r, u)| pos(r as f32 / 16.0, u as f32 / 16.0)));
        }
        points
    }

    /// Check that the parts of a block are as big as what's seen of it.
    fn check(block: Block, around: &[(IVec3, Block)], buried: u8) {
        // Hardly any.
        const GAP: f32 = 0.02;
        // Such as a door's latch.
        const STICKS_OUT: f32 = 2.0 * PIXEL + 0.001;
        // Needles are aimed at as whole blocks, though their clumps are round.
        let gap = if is_needles(block) { ROUNDED + GAP } else { GAP };
        let next = |to| around.iter().find(|a| a.0 == to).map_or(Block::Air, |a| a.1);
        let parts = in_snow(shape::parts(block, P, next), buried);
        let points = seen(block, around, buried);
        let within = |p: Vec3, part: &Part, by: f32| p.cmpge(part.min - by).all() && p.cmple(part.max + by).all();
        for part in &parts {
            let inside = points.iter().filter(|&&p| within(p, part, GAP));
            let (min, max) = inside.fold((Vec3::MAX, Vec3::MIN), |(min, max), &p| (min.min(p), max.max(p)));
            assert!(
                (min - part.min).max(part.max - max).max_element() <= gap,
                "there's a gap between {part:?} of {block:?} and what's seen: {min} to {max}; next to {around:?} in {buried} snow; see matter/src/shape.rs"
            );
        }
        // Most are in the same part as the one before.
        let mut last = 0;
        for &p in &points {
            let is_in = |i: &usize| within(p, &parts[*i], STICKS_OUT);
            let found = Some(last).filter(|i| *i < parts.len() && is_in(i)).or_else(|| (0..parts.len()).find(is_in));
            last = found.unwrap_or_default();
            assert!(
                found.is_some(),
                "{block:?} sticks out of its parts at {p}; next to {around:?} in {buried} snow; see matter/src/shape.rs"
            );
        }
    }

    /// All blocks, but of one wood only: the others are drawn the same.
    fn shapes() -> impl Iterator<Item = Block> {
        Block::ALL.iter().copied().filter(|&b| b.in_spruce() == b)
    }

    /// What counts as a plant, but is made of boxes.
    fn is_boxy_plant(block: Block) -> bool {
        block.is_nest() || block.is_hive() || block.cones().is_some() || block == Block::SpiderEggs
    }

    /// What isn't on the grid of pixels. Only plants that are drawn as an X, what turns, and water, which slopes, may stay here.
    fn is_off_grid(block: Block) -> bool {
        let is_x = (block.is_plant() && !block.is_litter() && !is_boxy_plant(block)) || block == Block::Web;
        let is_to_do = block.is_sign()
            || is_needles(block)
            || block.torch().is_some()
            || block.is_campfire()
            || block.rails().is_some();
        is_x || block.turner().is_some() || block.is_water() || is_to_do
    }

    #[test]
    fn blocks_are_whole_in_loose_snow() {
        // The faces of a block, without those of the snow.
        let seen_from_within = |block: Block, buried: u8| {
            let is_snow = |face: &&[Vertex]| face[0].layer() == textures::layer(Block::of_snow(8), 1);
            drawn(block, &[], buried).chunks(4).filter(|face| !is_snow(face)).count()
        };
        for block in [Block::Fence, Block::ThinSpruceLog] {
            assert!(
                drawn(block, &[], 0).chunks(4).any(|face| face.iter().all(|v| v.pos[1] == P.y as f32)),
                "{block:?}"
            );
            for buried in 1..8 {
                assert_eq!(seen_from_within(block, buried), seen_from_within(block, 0), "{block:?} in {buried}");
            }
        }
    }

    #[test]
    fn snow_as_high_as_the_ice_it_is_on_is_seen() {
        for layers in 1..=7 {
            let ice = shapes().find(|b| b.is_low_ice() && b.ice_layers() == Some(layers)).unwrap();
            let top = P.y as f32 + ice.height();
            let faces = drawn(ice, &[], layers);
            let tops = faces.chunks(4).filter(|face| face.iter().all(|v| v.pos[1] == top));
            let snow = textures::layer(Block::of_snow(layers), 1);
            assert_eq!(tops.map(|face| face[0].layer()).collect::<Vec<_>>(), [snow], "{ice:?}");
        }
    }

    #[test]
    fn blocks_are_on_the_grid_and_their_boxes_only_meet() {
        let mut failed = Vec::new();
        for block in shapes().filter(|&b| !is_off_grid(b)) {
            let beside: [&[(IVec3, Block)]; 4] = [
                &[],
                &[(IVec3::X, Block::Fence), (IVec3::NEG_X, Block::Fence)],
                &[(IVec3::Z, Block::Stone), (IVec3::NEG_Z, block)],
                &[(IVec3::X, block), (IVec3::Y, block), (IVec3::NEG_Y, block)],
            ];
            for around in beside {
                let layers = if block.stands_in_snow() { 0..6 } else { 0..1 };
                let faces = layers.map(|layers| drawn(block, around, layers)).collect::<Vec<_>>();
                let is_off = |p: Vec3| (p * 16.0 - (p * 16.0).round()).abs().max_element() > 1e-3;
                let off = faces.iter().flatten().map(|v| Vec3::from(v.pos) - P.as_vec3()).find(|&p| is_off(p));
                failed.extend(off.map(|p| format!("{block:?} by {around:?} is off the grid at {}", p * 16.0)));
                let shared = flicker::overlaps(&faces[0]).first().map(|part| (part.0 - P.as_vec3()) * 16.0);
                failed.extend(shared.map(|p| format!("{block:?} by {around:?} has boxes that overlap at {p}")));
            }
        }
        assert!(failed.is_empty(), "{} {}", failed.len(), failed.join("\n"));
    }

    #[test]
    fn boxes_have_the_sides_that_are_added_one_by_one() {
        let (min, max) = (Vec3::new(-0.3, 0.1, 0.2), Vec3::new(0.02, 0.8, 1.7));
        let lit = Lit { shade: 0.9, level: Level { sky: 0.5, fire: 0.2, pale: 0.0 } };
        let place = |p: Vec3| Vec3::new(5.0, 6.0, 7.0) + glam::Mat3::from_rotation_y(0.7) * p;
        let (mut whole, mut sides) = (Vec::new(), Vec::new());
        add_box(&mut whole, min, max, 300, lit, place);
        for face in FACES {
            add_side(&mut sides, [min, max], face, 300, from_corner([min, max], face), lit, place);
        }
        assert_eq!(whole.len(), sides.len());
        for (a, b) in whole.iter().zip(&sides) {
            assert!(Vec3::from(a.pos).distance(b.pos.into()) < 1e-5, "{:?} {:?}", a.pos, b.pos);
            assert_eq!((a.tex, a.level), (b.tex, b.level));
        }
    }

    #[test]
    fn every_wood_has_the_same_shapes() {
        let corners = |block| alone(&[(IVec3::ZERO, block)]).iter().map(|v| v.pos).collect::<Vec<_>>();
        for &block in Block::ALL.iter().filter(|b| b.in_spruce() != **b) {
            assert!(corners(block) == corners(block.in_spruce()), "{block:?}");
        }
    }

    /// What's outlined and pointed at is as big as what's drawn, for everything but rocks and sticks, which are drawn
    /// and outlined cell by cell.
    #[test]
    fn blocks_look_as_big_as_they_are() {
        look_as_big_as_they_are(0);
    }

    #[test]
    fn other_blocks_look_as_big_as_they_are() {
        look_as_big_as_they_are(1);
    }

    /// Every other block, as all of them take long.
    fn look_as_big_as_they_are(part: usize) {
        let (x, z, y) = ([IVec3::X, IVec3::NEG_X], [IVec3::Z, IVec3::NEG_Z], [IVec3::Y, IVec3::NEG_Y]);
        let places = [&x[..], &z, &y, &x[..1], &z[..1], &y[..1], &y[1..], &[IVec3::X, IVec3::Z]];
        for block in shapes().skip(part).step_by(2) {
            // What turns is never the same for long.
            if block == Block::Air
                || block.is_water()
                || block.is_litter()
                || block.turner().is_some()
                || block.in_engine()
                // Cones hang out of leaves, and pointing at those is enough.
                || block.has_cones()
            {
                continue;
            }
            check(block, &[], 0);
            // What's next to whole blocks and snow hides some of them.
            if block.is_thin_snow() || shape::parts(block, P, |_| Block::Air) == [Part::CELL] {
                continue;
            }
            // Stairs of another material, around a corner.
            let across = block.stairs().map(|s| Block::ClayStairs.put_as(Stairs { way: s.way.cross(IVec3::Y), ..s }));
            for other in [Block::Stone, Block::Fence, Block::TallGrassTop4, block].into_iter().chain(across) {
                for places in places {
                    let around: Vec<_> = places.iter().map(|&to| (to, other)).collect();
                    // What's right over them hides the snow on top.
                    let in_snow = other.is_stairs() && block.has_step() && !places.contains(&IVec3::Y);
                    let most = if in_snow { 8 } else { 0 };
                    (0..=most).for_each(|layers| check(block, &around, layers));
                }
            }
            if block.stands_in_snow() {
                for layers in 1..=8 {
                    check(block, &[], layers);
                }
            }
        }
    }

    /// The corners of what's drawn that's in a plane, by where they are: brightness, then daylight and firelight.
    fn lit(build: impl Fn(&mut Chunk), out: IVec3, far: f32) -> Vec<(Vec3, [u8; 3])> {
        let mut chunk = Chunk::default();
        (0..SIZE).for_each(|x| (0..SIZE).for_each(|z| (0..8).for_each(|y| chunk.set(x, y, z, Block::Stone))));
        build(&mut chunk);
        let air = &*AIR;
        let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
        chunks[4] = Arc::new(chunk);
        let mesh = Neighborhood {
            pos: ChunkPos::new(0, 0),
            chunks,
            buried: Places::default(),
            fills: Places::default(),
            stripped: PlaceSet::default(),
        }
        .mesh();
        let faces = mesh.solid.chunks_exact(4).filter(|face| {
            let at = |i: usize| Vec3::from(face[i].pos);
            let faces = (at(1) - at(0)).cross(at(2) - at(1)).normalize();
            faces.dot(out.as_vec3()) > 0.9 && face.iter().all(|v| Vec3::from(v.pos).dot(out.as_vec3()) == far)
        });
        faces.flatten().map(|v| (v.pos.into(), [v.tex[3], v.level[0], v.level[1]])).collect()
    }

    /// The top of stairs and upper slabs, which is as high as that of a whole block, is lit like it, between a wall and a
    /// torch.
    #[test]
    fn cut_blocks_are_lit_like_whole_ones() {
        let torch = *Block::ALL.iter().find(|b| b.torch().is_some_and(|t| t.lit && t.on.y != 0)).unwrap();
        let all = |corners: Vec<(Vec3, [u8; 3])>| {
            let mut all: HashMap<[i32; 3], [u8; 3]> = HashMap::default();
            for (p, light) in corners {
                all.insert((p * 2.0).round().as_ivec3().to_array(), light);
            }
            all
        };
        for cut in Block::ALL.iter().copied().filter(|b| b.is_top_slab() || b.is_stairs()) {
            // Their top is at the top of the cell.
            let room = |block: Block| {
                move |c: &mut Chunk| {
                    for y in 8..12 {
                        (4..12).for_each(|x| c.set(x, y, 4, Block::Planks));
                    }
                    c.set(6, 8, 10, torch);
                    c.set(8, 8, 5, block);
                }
            };
            let (whole, other) = (all(lit(room(Block::Stone), IVec3::Y, 9.0)), all(lit(room(cut), IVec3::Y, 9.0)));
            let mut compared = 0;
            for (at, light) in &whole {
                let Some(now) = other.get(at) else { continue };
                let close = light.iter().zip(now).all(|(a, b)| a.abs_diff(*b) <= 20);
                assert!(close, "{cut:?} at {at:?}: {now:?}, not {light:?}");
                compared += 1;
            }
            assert!(compared >= 2, "{cut:?}: {compared}");
        }
    }

    #[test]
    fn rows_of_roofing_lie_across_the_slope() {
        for block in Block::ALL.iter().copied().filter(|b| b.is_stairs()) {
            let way = block.stairs().unwrap().way;
            for face in FACES {
                let (out, right, up, _) = along_slope(block, face);
                assert!(out == face.0 && right.cross(up) == out, "{block:?} is seen from behind");
                let turns = out == IVec3::Y && block.is_roofing();
                assert_eq!(up, if turns { way } else { face.2 }, "{block:?}");
            }
        }
    }

    /// Where a slab is against a wall, both are darker there.
    #[test]
    fn corners_by_slabs_are_dark() {
        let wall = |c: &mut Chunk| (0..SIZE).for_each(|x| (8..11).for_each(|y| c.set(x, y, 4, Block::Planks)));
        for slab in Block::ALL.iter().copied().filter(|b| b.is_low_slab()) {
            let slabs = |c: &mut Chunk| {
                wall(c);
                (4..12).for_each(|x| (5..9).for_each(|z| c.set(x, 8, z, slab)));
            };
            let at = |corners: &[(Vec3, [u8; 3])], p: Vec3| corners.iter().find(|c| c.0 == p).map(|c| c.1[0]);
            let top = lit(slabs, IVec3::Y, 8.5);
            let (by_wall, away) = (at(&top, Vec3::new(8.0, 8.5, 5.0)), at(&top, Vec3::new(8.0, 8.5, 7.0)));
            assert!(by_wall.unwrap() < away.unwrap(), "{slab:?}: {by_wall:?}, {away:?}");
            let side = lit(slabs, IVec3::Z, 5.0);
            let (low, high) = (at(&side, Vec3::new(8.0, 8.5, 5.0)), at(&side, Vec3::new(8.0, 10.0, 5.0)));
            assert!(low.unwrap() < high.unwrap(), "{slab:?}: {low:?}, {high:?}");
            assert!(at(&side, Vec3::new(8.0, 8.0, 5.0)).is_none(), "the wall is drawn behind {slab:?}");
        }
    }

    /// Wherever the surface goes on from one cell to the next, both are as high along the edge they share.
    #[test]
    fn there_are_no_cracks_in_water() {
        let mut random = 1u32;
        let mut below = |n: u32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 16) % n
        };
        // A river bed with steps in it, and water that's as deep as it happens to be.
        let (mut chunk, mut fills) = (Chunk::default(), Places::default());
        for (x, z) in all_columns() {
            let (bed, top) = (3 + below(5) as i32, 7 + below(2) as i32);
            (0..=bed).for_each(|y| chunk.set(x, y, z, Block::Stone));
            (bed + 1..=top).for_each(|y| chunk.set(x, y, z, Block::Water));
            if top > bed {
                // About as high on both sides of many of the steps.
                let least = if top == 7 { 7 } else { 1 };
                fills.insert(IVec3::new(x, top, z), least + below(9) as u8);
            }
        }
        let air = &*AIR;
        let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
        chunks[4] = Arc::new(chunk);
        let around = Neighborhood {
            pos: ChunkPos::new(0, 0),
            chunks,
            buried: Places::default(),
            fills,
            stripped: PlaceSet::default(),
        };
        let blocks = Padded::new(&around, Light::unlit(&around.chunks));
        let (mut level, mut sloping) = (0, 0);
        let cells =
            (1..SIZE - 1).flat_map(|x| (1..SIZE - 1).flat_map(move |z| (6..9).map(move |y| IVec3::new(x, y, z))));
        for p in cells.filter(|&p| is_surface(&blocks, p)) {
            for (out, right) in [(IVec3::X, IVec3::Z), (IVec3::Z, IVec3::X)] {
                let Some(q) = goes_on(&blocks, p, p + out) else { continue };
                assert_eq!(goes_on(&blocks, q, p.with_y(q.y)), Some(p));
                for side in [right, -right] {
                    let here = p.y as f32 + water_height(&blocks, p, out + side);
                    let there = q.y as f32 + water_height(&blocks, q, side - out);
                    assert!((here - there).abs() < 1e-4, "a crack between {p} and {q}: {here} and {there}");
                }
                *if p.y == q.y { &mut level } else { &mut sloping } += 1;
            }
        }
        assert!(level > 10 && sloping > 10, "{level} {sloping}");
    }

    /// The surface of a lake goes on under what's built right over it, but what's down in the lake has none under it.
    #[test]
    fn a_lake_has_a_surface_under_what_is_built_over_it() {
        const TOP: i32 = WATER_LEVEL;
        let middle = IVec3::new(8, 0, 8);
        // How high the parts of the surface in the middle are, with stone there, and the water under it so full, maybe
        // around another block.
        let surfaces_around = |under: Option<Block>, stone: std::ops::RangeInclusive<i32>, fill: Option<u8>| {
            let mut chunk = Chunk::default();
            for (x, z) in all_columns() {
                (TOP - 4..=TOP).for_each(|y| chunk.set(x, y, z, Block::Water));
            }
            // Some was poured on it, and ran off.
            for (x, z) in all_columns() {
                chunk.set(x, TOP + 1, z, Block::Water);
                chunk.set(x, TOP + 1, z, Block::Air);
            }
            for (x, z) in (7..10).flat_map(|x| (7..10).map(move |z| (x, z))) {
                if let Some(under) = under {
                    chunk.set(x, stone.start() - 1, z, under);
                }
                stone.clone().for_each(|y| chunk.set(x, y, z, Block::Stone));
            }
            let air = &*AIR;
            let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
            chunks[4] = Arc::new(chunk);
            let around = Neighborhood {
                pos: ChunkPos::new(0, 0),
                chunks,
                buried: Places::default(),
                fills: all_columns().filter_map(|(x, z)| Some((IVec3::new(x, stone.start() - 1, z), fill?))).collect(),
                stripped: PlaceSet::default(),
            };
            let water = around.mesh_in(Light::unlit(&around.chunks)).water;
            let faces = water.chunks(4).map(|face| [0, 1, 2, 3].map(|i| Vec3::from(face[i].pos)));
            let is_there = |face: &[Vec3; 4]| {
                let (low, high) = (face[0].min(face[2]), face[0].max(face[2]));
                low.y == high.y && low.y > (TOP - 4) as f32 && low.x == middle.x as f32 && low.z == middle.z as f32
            };
            faces.filter(is_there).map(|face| face[0].y).collect::<Vec<_>>()
        };
        let surfaces = |stone, fill| surfaces_around(None, stone, fill);
        let open = TOP as f32 + FULL - UNDER_PIXELS;
        assert_eq!(surfaces(TOP + 5..=TOP + 5, None), [open]);
        assert_eq!(surfaces(TOP + 1..=TOP + 1, None), [open]);
        // It touches the stone, and would flicker.
        assert!(surfaces(TOP + 1..=TOP + 1, Some(16)).is_empty());
        // Only the one over it.
        assert_eq!(surfaces(TOP - 1..=TOP - 1, None), [open]);
        assert_eq!(surfaces(TOP - 1..=TOP - 1, Some(16)), [open]);
        // It sank, and there's air between them.
        assert_eq!(surfaces(TOP - 1..=TOP - 1, Some(4)), [TOP as f32 - 1.75 - UNDER_PIXELS, open]);
        // The same with a fence in the water, where it's always known how full that is.
        assert_eq!(surfaces_around(Some(Block::Fence), TOP - 1..=TOP - 1, Some(14)), [open]);
        assert_eq!(
            surfaces_around(Some(Block::Fence), TOP - 1..=TOP - 1, Some(4)),
            [TOP as f32 - 1.75 - UNDER_PIXELS, open]
        );
        assert_eq!(surfaces_around(Some(Block::Fence), TOP + 1..=TOP + 1, Some(14)), [open]);
    }

    /// Water looks the same with a fence or a slab in it, and it ends where that's dry.
    #[test]
    fn water_goes_on_around_what_stands_in_it() {
        let middle = IVec3::new(8, 5, 8);
        let water = |block: Block, fill: Option<u8>| {
            let mut chunk = Chunk::default();
            for (x, z) in all_columns() {
                (0..5).for_each(|y| chunk.set(x, y, z, Block::Stone));
                chunk.set(x, 5, z, Block::Water);
            }
            chunk.set(middle.x, middle.y, middle.z, block);
            let air = &*AIR;
            let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
            chunks[4] = Arc::new(chunk);
            let around = Neighborhood {
                pos: ChunkPos::new(0, 0),
                chunks,
                buried: Places::default(),
                fills: fill.map(|fill| (middle, fill)).into_iter().collect(),
                stripped: PlaceSet::default(),
            };
            let mesh = around.mesh_in(Light::unlit(&around.chunks));
            mesh.water.iter().map(|v| v.pos.map(|a| (a * 100.0).round() as i32)).collect::<Vec<_>>()
        };
        let open = water(Block::Water, None);
        for block in [Block::Fence, Block::Slab, Block::Stairs, Block::ThinSpruceLog, Block::Ladder, Block::Table] {
            assert_eq!(water(block, Some(14)), open, "{block:?}");
            assert_ne!(water(block, None), open, "{block:?}");
        }
    }

    /// Neither its surface, however full it is, nor its side where it's a step down to lower water.
    #[test]
    fn water_does_not_flicker_on_what_stands_in_it() {
        let middle = IVec3::new(8, 5, 8);
        let flickers = |block: Block, fill: u8, is_step: bool| {
            let mut chunk = Chunk::default();
            for (x, z) in (5..12).flat_map(|x| (5..12).map(move |z| (x, z))) {
                chunk.set(x, 4, z, Block::Stone);
                chunk.set(x, 5, z, Block::Water);
            }
            chunk.set(middle.x, middle.y, middle.z, block);
            if is_step {
                chunk.set(middle.x, middle.y + 1, middle.z, Block::Water);
            }
            let air = &*AIR;
            let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
            chunks[4] = Arc::new(chunk);
            let around = Neighborhood {
                pos: ChunkPos::new(0, 0),
                chunks,
                buried: Places::default(),
                fills: (5..12).flat_map(|x| (5..12).map(move |z| (IVec3::new(x, 5, z), fill))).collect(),
                stripped: PlaceSet::default(),
            };
            let mesh = around.mesh_in(Light::unlit(&around.chunks));
            !flicker::find(&[mesh.solid, mesh.water].concat(), vec![]).is_empty()
        };
        let trapdoors = shapes().filter(|b| b.is_open_trapdoor());
        let mut found = Vec::new();
        for block in trapdoors.chain([Block::Fence, Block::Ladder, Block::ClayWall]) {
            for (fill, is_step) in [(14, false), (16, false), (14, true), (16, true)] {
                if flickers(block, fill, is_step) {
                    found.push((block, fill, is_step));
                }
            }
        }
        assert_eq!(found, []);
    }

    /// Leaves move in the wind, but not where they're on a log, which doesn't. Even if that's in another chunk.
    #[test]
    fn only_leaves_move_in_the_wind() {
        let (mut chunk, mut beside) = (Chunk::default(), Chunk::default());
        for (x, y) in (0..5).flat_map(|x| (10..14).map(move |y| (x, y))) {
            chunk.set(x, y, 8, Block::SpruceLeaves);
        }
        chunk.set(4, 14, 8, Block::Snow);
        (5..14).for_each(|y| beside.set(SIZE - 1, y, 8, Block::SpruceLog));
        let air = &*AIR;
        let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
        chunks[4] = Arc::new(chunk);
        chunks[1] = Arc::new(beside);
        let mut around = Neighborhood {
            pos: ChunkPos::new(0, 0),
            chunks,
            buried: Places::default(),
            fills: Places::default(),
            stripped: PlaceSet::default(),
        };
        let loose = |v: &Vertex| (v.tex[1] & SWAYS != 0).then_some(v.level[2]);
        for vertex in around.mesh_in(Light::unlit(&around.chunks)).solid {
            let far = (vertex.pos[0] * 10.0).round().min(LOOSE as f32 * 10.0) as u8;
            assert_eq!(loose(&vertex), Some(far), "{:?}", vertex.pos);
        }
        around.chunks.swap(1, 4);
        let logs = around.mesh_in(Light::unlit(&around.chunks)).solid;
        assert!(!logs.is_empty() && logs.iter().all(|v| loose(v).is_none()));
    }

    /// All blocks take long, so each of these tests has every fourth.
    #[test]
    fn blocks_do_not_flicker_1() {
        do_not_flicker(0);
    }

    #[test]
    fn blocks_do_not_flicker_2() {
        do_not_flicker(1);
    }

    #[test]
    fn blocks_do_not_flicker_3() {
        do_not_flicker(2);
    }

    #[test]
    fn blocks_do_not_flicker_4() {
        do_not_flicker(3);
    }

    const FLICKER_PARTS: usize = 4;

    fn do_not_flicker(part: usize) {
        let failed = flickering(part);
        assert!(failed.is_empty(), "{} {}", failed.len(), failed.join("\n"));
    }

    /// A block with others beside it, and so many layers of snow around those that stand in it.
    #[derive(Debug)]
    struct Setting {
        block: Block,
        other: Block,
        places: &'static [IVec3],
        layers: u8,
        in_ice: bool,
    }

    impl Setting {
        /// Every one of a part of all blocks.
        fn all(part: usize) -> Vec<Self> {
            const X: [IVec3; 2] = [IVec3::X, IVec3::NEG_X];
            const Y: [IVec3; 2] = [IVec3::Y, IVec3::NEG_Y];
            const Z: [IVec3; 2] = [IVec3::Z, IVec3::NEG_Z];
            const PLACES: [&[IVec3]; 9] = [&[], &X, &Z, &Y, &[X[0]], &[Z[0]], &[Y[0]], &[Y[1]], &[IVec3::X, IVec3::Z]];
            let mut all = Vec::new();
            for block in shapes().skip(part).step_by(FLICKER_PARTS) {
                // Whole blocks can't.
                let is_whole = shape::parts(block, P, |_| Block::Air) == [Part::CELL];
                if block == Block::Air || block.is_water() || (is_whole && block != Block::Stone) {
                    continue;
                }
                let others = [Block::Stone, Block::Fence, Block::Gate, Block::Snow3, block];
                let across = block.stairs().map(|s| block.put_to(s.way.cross(IVec3::Y)));
                for other in others.into_iter().chain(across).filter(|b| b.to_other_half().is_none()) {
                    // By itself, it's the same whatever else there is.
                    for places in PLACES.into_iter().filter(|places| !places.is_empty() || other == Block::Stone) {
                        let most = if block.stands_in_snow() { 8 } else { 0 };
                        // Not all that there are, which would take long.
                        for layers in [0, 1, 3, 4, 8].into_iter().filter(|&n| n <= most) {
                            all.push(Self { block, other, places, layers, in_ice: false });
                            // In ice, it's enough to look at it by itself.
                            if block.holds_water() && places.is_empty() && layers == 0 {
                                all.push(Self { block, other, places, layers, in_ice: true });
                            }
                        }
                    }
                }
            }
            all
        }

        /// Where to put it by itself, if what it looks like is random by where it is.
        fn alone_at(&self) -> Option<[IVec3; 2]> {
            let is_random = self.block.is_dug_out() || self.block.is_campfire();
            is_random.then_some([P, IVec3::new(5, 8, 10)])
        }

        /// Put it there. The ground under it isn't drawn, but hides what's there, like whole blocks and snow do.
        fn put(&self, p: IVec3, chunk: &mut Chunk, buried: &mut Places<IVec3, u8>, solids: &mut Vec<flicker::Solid>) {
            let &Self { block, other, places, layers, .. } = self;
            chunk.set(p.x, p.y, p.z, block);
            let below = p.as_vec3() - Vec3::Y;
            solids.push(flicker::Solid::new(below - 2.0, below + Vec3::new(3.0, 1.0, 3.0)));
            let mut bury = |q: IVec3, standing: Block| {
                if layers > 0 {
                    let top = Vec3::new(1.0, f32::from(layers) / 8.0, 1.0);
                    solids.push(flicker::Solid::new(q.as_vec3(), q.as_vec3() + top));
                    buried.insert(q, layers);
                    // Where a side of a box is cut off, it isn't found as a whole one.
                    if !is_off_grid(standing) {
                        let parts = shape::parts(standing, q, |_| Block::Air);
                        solids.extend(
                            parts.iter().map(|p| flicker::Solid::new(q.as_vec3() + p.min, q.as_vec3() + p.max)),
                        );
                    }
                }
            };
            bury(p, block);
            // There's never half a bed.
            let rest = block.bed().map(|bed| {
                let is_rest = |b: &&Block| b.bed().is_some_and(|b| b.way == bed.way && b.is_head != bed.is_head);
                (bed.to_other, *Block::ALL.iter().find(is_rest).unwrap())
            });
            let rest = rest.or(block.large_bed().map(|to| (to, Block::LargeBed.put_to(-to))));
            let beside = places.iter().map(|&to| (to, other)).filter(|b| rest.is_none_or(|r| r.0 != b.0));
            for (q, other) in beside.chain(rest).map(|(to, other)| (p + to, other)) {
                chunk.set(q.x, q.y, q.z, other);
                if other.stands_in_snow() {
                    bury(q, other);
                }
            }
            if other == Block::Stone {
                let whole = places.iter().map(|&to| (p + to).as_vec3());
                solids.extend(whole.map(|q| flicker::Solid::new(q, q + 1.0)));
            }
        }
    }

    /// What flickers, of one part of all blocks. As many as fit are in the same chunk, too far apart to change each other: to
    /// draw one takes about as long as to draw all of them.
    fn flickering(part: usize) -> Vec<String> {
        const APART: i32 = 4;
        const ACROSS: i32 = SIZE / APART;
        let place = |i: usize| IVec3::new(i as i32 % ACROSS * APART + 2, P.y, i as i32 / ACROSS * APART + 2);
        let (random, same): (Vec<_>, Vec<_>) = Setting::all(part).into_iter().partition(|s| s.alone_at().is_some());
        let mut failed = Vec::new();
        for settings in same.chunks((ACROSS * ACROSS) as usize) {
            failed.extend(flickering_in(settings.iter().enumerate().map(|(i, s)| (place(i), s)).collect()));
        }
        for setting in &random {
            failed.extend(setting.alone_at().into_iter().flatten().flat_map(|p| flickering_in(vec![(p, setting)])));
        }
        failed
    }

    /// The same in a chunk with these in it.
    fn flickering_in(settings: Vec<(IVec3, &Setting)>) -> Vec<String> {
        let (mut chunk, mut buried, mut solids) = (Chunk::default(), Places::default(), Vec::new());
        for (p, setting) in &settings {
            setting.put(*p, &mut chunk, &mut buried, &mut solids);
        }
        let iced = settings.iter().filter(|(_, setting)| setting.in_ice);
        let fills = iced.map(|&(p, _)| (p, kept(14, Block::Ice))).collect();
        let air = &*AIR;
        let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
        chunks[4] = Arc::new(chunk);
        let around = Neighborhood { pos: ChunkPos::new(0, 0), chunks, buried, fills, stripped: PlaceSet::default() };
        let mut found = flicker::find(&around.mesh_in(Light::unlit(&around.chunks)).solid, solids);
        // What's on the ground isn't seen from below.
        found.retain(|(at, way, _)| way.y >= -0.9 || !(0.48..0.52).contains(&(at.y + 0.5).fract()));
        let tell = |(at, way, textures): (Vec3, Vec3, [u16; 2])| {
            let far = |p: IVec3| (p.as_vec3() + 0.5).distance(at);
            let (p, setting) = settings.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0))).expect("it's of one");
            format!("{setting:?}: {}, facing {way}, {textures:?}", at - p.as_vec3())
        };
        found.into_iter().map(tell).collect()
    }

    /// They can be put on walls, with nothing under them.
    #[test]
    fn crates_and_chests_do_not_flicker_from_below() {
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        for block in [
            Block::Crate,
            Block::StoneCrate,
            Block::IronBoundCrate,
            Block::Chest,
            Block::StoneChest,
            Block::IronBoundChest,
        ] {
            let mut out = Vec::new();
            crate_or_chest(&mut out, block, lit, |p| p);
            assert_eq!(flicker::find(&out, vec![]), [], "{block:?}");
        }
    }

    /// Up to where water could be, everything is drawn anyway.
    const OVER_WATER: i32 = WATER_LEVEL;

    #[test]
    fn ice_around_a_post_is_not_dark_under_what_is_on_that() {
        let p = IVec3::new(8, OVER_WATER, 8);
        let mut chunk = Chunk::default();
        chunk.set(p.x, p.y, p.z, Block::Fence);
        chunk.set(p.x, p.y + 1, p.z, Block::Planks);
        let mut chunks: [_; 9] = std::array::from_fn(|_| AIR.clone());
        chunks[4] = Arc::new(chunk);
        let mesh = Neighborhood {
            pos: ChunkPos::new(0, 0),
            chunks,
            buried: Places::default(),
            fills: [(p, kept(14, Block::Ice))].into_iter().collect(),
            stripped: PlaceSet::default(),
        }
        .mesh();
        let ice: Vec<_> = mesh.solid.iter().filter(|v| v.layer() == textures::layer(Block::Ice, 1)).collect();
        assert!(!ice.is_empty() && ice.iter().all(|v| v.level[0] > 100), "{:?}", ice.first().map(|v| v.level));
    }

    #[test]
    fn open_gates_and_doors_are_seen_however_high_they_are_stacked() {
        for block in [Block::OpenGate, Block::OpenDoor] {
            let stack: Vec<_> = (OVER_WATER..OVER_WATER + 8).map(|y| (IVec3::Y * y, block)).collect();
            let top = alone(&stack).iter().map(|v| v.pos[1]).fold(0.0, f32::max);
            assert!(top > OVER_WATER as f32 + 7.5, "{block:?}: {top}");
        }
    }

    #[test]
    fn bees_nests_are_seen_high_up_on_a_trunk() {
        let trunk: Vec<_> = (0..OVER_WATER + 2).map(|y| (IVec3::new(0, y, -1), Block::DeadLog)).collect();
        let with_nest = [&trunk[..], &[(IVec3::Y * OVER_WATER, Block::Hive3)]].concat();
        assert!(alone(&with_nest).len() > alone(&trunk).len());
    }

    #[test]
    fn waves_are_smooth_in_old_worlds() {
        let time = 1e7;
        let steps = (0..100).map(|i| time + f64::from(i) / 144.0);
        let all: Vec<_> = steps.map(|time| wave(time, 2.5, 1.0)).collect();
        assert!(all.windows(2).all(|w| w[0] != w[1] && (w[0] - w[1]).abs() < 0.02));
    }

    #[test]
    fn cones_hang_on_round_needles() {
        let around = [(IVec3::X, Block::PineLeaves), (IVec3::NEG_X, Block::PineLeaves)];
        let points = seen(Block::PineCones, &around, 0);
        // Where its needles end, along z.
        let end = seen(Block::PineLeaves, &around, 0).iter().map(|p| p.z).fold(0.0, f32::max);
        let cone = shape::hanging_cones(P, |to| around.iter().find(|a| a.0 == to).map_or(Block::Air, |a| a.1));
        let out = cone.iter().map(|c| c.max.z).fold(0.0, f32::max);
        let seen_out = points.iter().map(|p| p.z).fold(0.0, f32::max);
        assert!(out > 1.1 && end < 0.9, "{out} {end}");
        // As far out of the needles as out of a whole block.
        assert!((seen_out - end - (out - 1.0)).abs() < 0.03, "{seen_out} {end} {out}");
    }

    #[test]
    fn limbs_that_turn_or_go_up_are_in_one_piece() {
        let (up, x, z) = (Block::ThinPineLog, Block::ThinPineLogX, Block::ThinPineLogZ);
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        for block in [up, x, z] {
            for (to, other) in sides.into_iter().flat_map(|to| [up, x, z].map(|other| (to, other))) {
                check(block, &[(to, other)], 0);
                let reaches = seen(block, &[(to, other)], 0).iter().any(|p| (*p - 0.5).dot(to.as_vec3()) > 0.49);
                let meets = block.axis() == to.abs() || other.axis() == to.abs();
                assert_eq!(reaches, meets, "{block:?} {other:?} {to}");
            }
        }
    }

    #[test]
    fn clumps_of_needles_are_round_and_stay_whole() {
        let wide = |around: &[(IVec3, Block)]| {
            let points = seen(Block::PineLeaves, around, 0);
            let along =
                |of: fn(&Vec3) -> f32| points.iter().map(of).fold((9.0f32, -9.0f32), |a, b| (a.0.min(b), a.1.max(b)));
            along(|p| p.x)
        };
        let alone = wide(&[]);
        assert!(alone.0 > 0.1 && alone.1 < 0.9 && alone.1 - alone.0 > 0.5, "{alone:?}");
        // Not toward what else there is, like the log that it's on, which would leave a gap.
        assert_eq!(wide(&[(IVec3::X, Block::PineLog)]).1, 1.0);
        // Corners that two share are in the same place for both.
        let [a, b] = [(IVec3::X, 1.0), (IVec3::NEG_X, 0.0)].map(|(to, side)| {
            let mut shared: Vec<_> = seen(Block::PineLeaves, &[(to, Block::PineLeaves)], 0)
                .into_iter()
                .filter(|p| (p.x - side).abs() < 1e-4)
                .map(|p| [p.y, p.z].map(|v| (v * 100.0).round() as i32))
                .collect();
            shared.sort_unstable();
            shared.dedup();
            shared
        });
        let ends = |all: &[[i32; 2]]| (all.first().copied(), all.last().copied());
        assert!(!a.is_empty() && ends(&a) == ends(&b), "{a:?} {b:?}");
    }
}
