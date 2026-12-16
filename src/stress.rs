//! The stress view: how close blocks are to falling, for the shader, and the block that's about to be placed.

use crate::mesh::{self, Vertex};
use glam::{IVec3, Vec3};
use taiga_sim::chunk::{ChunkPos, HEIGHT, SIZE};
use taiga_sim::hash::{HashMap, HashSet};
use taiga_sim::news::{Answer, Question};
use taiga_sim::places::Places;
use taiga_sim::structure::REACH;
use taiga_sim::{Block, Sim};

/// How many chunks around the player it sees, along x and z. Past them, nothing shows any. The shader knows this too.
const CHUNKS: i32 = 8;
/// What's about to be placed gets its turn every other time. This is how many turns until it's looked at again, though
/// nothing seems to have changed.
const GHOST_TIMES: u32 = 5;
/// How many times it asks until it does so about a chunk that didn't change.
const TURN_TIMES: usize = 2;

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
    /// How many times it has asked.
    times: usize,
}

fn place(pos: ChunkPos) -> (i32, i32) {
    (pos.x.rem_euclid(CHUNKS), pos.z.rem_euclid(CHUNKS))
}

/// The chunks where stress may be different once a block is.
fn in_reach(at: IVec3) -> impl Iterator<Item = ChunkPos> {
    // Its own may be between those.
    const _: () = assert!(REACH <= SIZE);
    let by = [-REACH, 0, REACH];
    by.into_iter().flat_map(move |x| by.map(|z| ChunkPos::of_block(at.x + x, at.z + z)))
}

impl Stress {
    /// Returns what to ask to catch up with the simulation.
    pub fn ask(&mut self, queue: &wgpu::Queue, texture: &wgpu::Texture, sim: &Sim) -> Option<Question> {
        let log = sim.world.log();
        if !self.on {
            // It's all out of date when it's next turned on.
            for (place, _) in self.held.drain() {
                write(queue, texture, place, &Places::default());
            }
            self.stale.clear();
            self.ghost.clear();
            self.ghost_of = Default::default();
            self.log_seen = log.len();
            return None;
        }
        for change in &log[self.log_seen.min(log.len())..] {
            self.stale.extend(in_reach(change.at));
        }
        self.log_seen = log.len();

        let here = ChunkPos::containing(sim.player.pos);
        self.center = IVec3::new(here.x, 0, here.z);
        let around = -CHUNKS / 2..CHUNKS / 2;
        let near = around.clone().flat_map(|x| around.clone().map(move |z| ChunkPos::new(here.x + x, here.z + z)));
        let mut near: Vec<_> = near.filter(|&pos| sim.world.chunk(pos).is_some()).collect();
        near.sort_by_key(|pos| (pos.distance_squared(here), pos.x, pos.z));
        self.held.retain(|&place, pos| {
            let keep = near.contains(pos);
            if !keep {
                write(queue, texture, place, &Places::default());
            }
            keep
        });
        self.stale.retain(|pos| near.contains(pos));

        // It's slow, so only one thing at a time.
        self.times += 1;
        if self.times.is_multiple_of(2) && self.is_ghost_outdated(sim) {
            return Some(Question::StressOfPlacing);
        }
        // Any that changed, or else any that's missing, or else the next in turn, as snow isn't in the log.
        let changed = near.iter().find(|pos| self.stale.contains(pos));
        let missing = || near.iter().find(|&&pos| !self.held.contains_key(&place(pos)));
        let turn = || near.get(self.times / TURN_TIMES % near.len().max(1));
        let is_turn = self.times.is_multiple_of(TURN_TIMES);
        let pos = *changed.or_else(missing).or_else(|| turn().filter(|_| is_turn))?;
        self.stale.remove(&pos);
        Some(Question::Stress(pos))
    }

    pub fn learn(&mut self, queue: &wgpu::Queue, texture: &wgpu::Texture, answer: &Answer) {
        match answer {
            Answer::Stress(pos, stresses) if self.on => {
                write(queue, texture, place(*pos), stresses);
                self.held.insert(place(*pos), *pos);
            }
            Answer::StressOfPlacing(blocks, stress) if self.on => self.ghost = ghost(blocks, byte(*stress)),
            _ => {}
        }
    }

    /// Whether something is about to be placed whose stress may have changed. If nothing is, what was shown goes away.
    fn is_ghost_outdated(&mut self, sim: &Sim) -> bool {
        let of = (sim.placing(), sim.world.log().len());
        self.ghost_age += 1;
        if of == self.ghost_of && self.ghost_age < GHOST_TIMES {
            return false;
        }
        self.ghost_age = 0;
        self.ghost_of = of;
        if self.ghost_of.0.is_empty() {
            self.ghost.clear();
        }
        !self.ghost_of.0.is_empty()
    }

    /// How many times to update it until all of it is there.
    pub const UPDATES: i32 = 2 * CHUNKS * CHUNKS;
}

/// What's about to be placed, all of it with this stress.
fn ghost(blocks: &[(IVec3, Block)], stress: u8) -> Vec<Vertex> {
    let Some(&(first, _)) = blocks.first() else { return Vec::new() };
    let blocks: Vec<_> = blocks.iter().map(|&(p, block)| (p - first, block)).collect();
    let mut ghost = mesh::alone(&blocks);
    let middle = Vec3::splat(0.5);
    for vertex in &mut ghost {
        // Not quite as big as its cell, so that its sides don't flicker against others.
        let pos = middle + (Vec3::from(vertex.pos) - middle) * 0.98;
        vertex.pos = (first.as_vec3() + pos).to_array();
        vertex.level[3] = stress;
    }
    ghost
}

fn byte(stress: f32) -> u8 {
    (stress.min(1.0) * 255.0).round() as u8
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, (x, z): (i32, i32), stresses: &Places<IVec3, f32>) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_noticed_in_every_chunk_that_it_reaches() {
        for at in (0..SIZE).map(|v| IVec3::new(v, 60, SIZE - 1 - v)) {
            let found: HashSet<_> = in_reach(at).collect();
            let reached = (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |z| (x, z)));
            let reached: HashSet<_> = reached.map(|(x, z)| ChunkPos::of_block(at.x + x, at.z + z)).collect();
            assert!(found == reached, "{at}");
        }
    }
}
