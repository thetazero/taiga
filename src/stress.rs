//! The stress view: how close blocks are to falling, for the shader, and the block that's about to be placed.

use crate::mesh::{self, Vertex};
use glam::{IVec3, Vec3};
use taiga_sim::chunk::{ChunkPos, HEIGHT, SIZE};
use taiga_sim::hash::{HashMap, HashSet};
use taiga_sim::structure::REACH;
use taiga_sim::{Block, Sim};

/// How many chunks around the player it sees, along x and z. Past them, nothing shows any. The shader knows this too.
const CHUNKS: i32 = 8;
/// Every other frame, how many until what's about to be placed is looked at again, though nothing seems to have changed.
const GHOST_FRAMES: u32 = 10;
/// Frames between looking at a chunk again.
const TURN_FRAMES: usize = 3;

#[derive(Default)]
pub struct Stress {
    pub on: bool,
    /// The chunk that the player is in, with a y of 0.
    pub center: IVec3,
    /// What's about to be placed.
    pub ghost: Vec<Vertex>,
    /// That, and how much of the world's log there was then.
    ghost_of: (Vec<(IVec3, Block)>, usize),
    ghost_age: u32,
    /// What's in each place of the texture. Those that are a texture's width apart share one.
    held: HashMap<(i32, i32), ChunkPos>,
    /// Something changed in or near these.
    stale: HashSet<ChunkPos>,
    log_seen: usize,
    frame: usize,
}

fn place(pos: ChunkPos) -> (i32, i32) {
    (pos.x.rem_euclid(CHUNKS), pos.z.rem_euclid(CHUNKS))
}

impl Stress {
    /// Catch up with the simulation.
    pub fn update(&mut self, queue: &wgpu::Queue, texture: &wgpu::Texture, sim: &Sim) {
        if !self.on {
            // It's all out of date when it's next turned on.
            for (place, _) in self.held.drain() {
                write(queue, texture, place, &HashMap::default());
            }
            self.stale.clear();
            self.ghost.clear();
            self.ghost_of = Default::default();
            self.log_seen = sim.world.changes_logged();
            return;
        }
        let changes = sim.world.log_since(self.log_seen);
        if changes.is_none() {
            // Too much changed to tell.
            self.stale.extend(self.held.values());
        }
        for change in changes.unwrap_or_default() {
            for (dx, dz) in [(-REACH, -REACH), (-REACH, REACH), (REACH, -REACH), (REACH, REACH)] {
                self.stale.insert(ChunkPos::of_block(change.at.x + dx, change.at.z + dz));
            }
        }
        self.log_seen = sim.world.changes_logged();

        let here = ChunkPos::containing(sim.player.pos);
        self.center = IVec3::new(here.x, 0, here.z);
        let around = -CHUNKS / 2..CHUNKS / 2;
        let near = around.clone().flat_map(|x| around.clone().map(move |z| ChunkPos::new(here.x + x, here.z + z)));
        let mut near: Vec<_> = near.filter(|&pos| sim.world.chunk(pos).is_some()).collect();
        near.sort_by_key(|pos| (pos.distance_squared(here), pos.x, pos.z));
        self.held.retain(|&place, pos| {
            let keep = near.contains(pos);
            if !keep {
                write(queue, texture, place, &HashMap::default());
            }
            keep
        });
        self.stale.retain(|pos| near.contains(pos));

        // It's slow, so only one thing a frame.
        self.frame += 1;
        if self.frame.is_multiple_of(2) && self.update_ghost(sim) {
            return;
        }
        // Any that changed, or else any that's missing, or else the next in turn, as snow isn't in the log.
        let changed = near.iter().find(|pos| self.stale.contains(pos));
        let missing = || near.iter().find(|&&pos| !self.held.contains_key(&place(pos)));
        let turn = || near.get(self.frame / TURN_FRAMES % near.len().max(1));
        let is_turn = self.frame.is_multiple_of(TURN_FRAMES);
        if let Some(&pos) = changed.or_else(missing).or_else(|| turn().filter(|_| is_turn)) {
            self.stale.remove(&pos);
            write(queue, texture, place(pos), &sim.world.stresses(pos));
            self.held.insert(place(pos), pos);
        }
    }

    /// Returns whether that took a while.
    fn update_ghost(&mut self, sim: &Sim) -> bool {
        let of = (sim.placing(), sim.world.changes_logged());
        self.ghost_age += 1;
        if of == self.ghost_of && self.ghost_age < GHOST_FRAMES {
            return false;
        }
        self.ghost_age = 0;
        self.ghost.clear();
        if let Some(&(first, _)) = of.0.first() {
            let stress = byte(sim.world.stress_with(&of.0));
            let blocks: Vec<_> = of.0.iter().map(|&(p, block)| (p - first, block)).collect();
            self.ghost = mesh::alone(&blocks);
            let middle = Vec3::splat(0.5);
            for vertex in &mut self.ghost {
                // Not quite as big as its cell, so that its sides don't flicker against others.
                let pos = middle + (Vec3::from(vertex.pos) - middle) * 0.98;
                vertex.pos = (first.as_vec3() + pos).to_array();
                vertex.level[3] = stress;
            }
        }
        self.ghost_of = of;
        !self.ghost.is_empty()
    }

    /// How many times to update it until all of it is there.
    pub const UPDATES: i32 = 2 * CHUNKS * CHUNKS;
}

fn byte(stress: f32) -> u8 {
    (stress.min(1.0) * 255.0).round() as u8
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, (x, z): (i32, i32), stresses: &HashMap<IVec3, f32>) {
    let mut cells = vec![0; (SIZE * SIZE * HEIGHT) as usize];
    for (p, &stress) in stresses.iter().filter(|(p, _)| (0..HEIGHT).contains(&p.y)) {
        let (x, z) = (p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE));
        cells[((z * HEIGHT + p.y) * SIZE + x) as usize] = byte(stress);
    }
    let (size, height) = (SIZE as u32, HEIGHT as u32);
    let origin = wgpu::Origin3d { x: (x * SIZE) as u32, y: 0, z: (z * SIZE) as u32 };
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { origin, ..texture.as_image_copy() },
        &cells,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size), rows_per_image: Some(height) },
        wgpu::Extent3d { width: size, height, depth_or_array_layers: size },
    );
}

pub fn texture(device: &wgpu::Device) -> wgpu::Texture {
    let width = (CHUNKS * SIZE) as u32;
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height: HEIGHT as u32, depth_or_array_layers: width },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
