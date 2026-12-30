//! The stress view: how close blocks are to falling, for the shader, and the block that's about to be placed.

use crate::mesh::{self, Vertex};
use crate::sight::Nearby;
use glam::{IVec3, Vec3};
use taiga_sim::changes::LogReader;
use taiga_sim::chunk::{ChunkPos, HEIGHT, SIZE, in_chunk};
use taiga_sim::grid::grid;
use taiga_sim::hash::HashSet;
use taiga_sim::news::{Answer, Question};
use taiga_sim::places::Places;
use taiga_sim::stress::REACH;
use taiga_sim::{Block, Sim};

/// How many chunks around the player it sees, along x and z. Past them, nothing shows any.
pub const CHUNKS: i32 = 8;
/// What's about to be placed gets its turn every other time. This is how many turns until it's looked at again, though
/// nothing seems to have changed.
const GHOST_TIMES: u32 = 5;
/// How many times it asks until it does so about a chunk that didn't change.
const TURN_TIMES: usize = 2;

pub struct Stress {
    /// The chunk that the player is in, with a y of 0.
    pub center: IVec3,
    /// What's about to be placed.
    pub ghost: Vec<Vertex>,
    /// That, and how many `changes` there were then.
    ghost_of: (Vec<(IVec3, Block)>, usize),
    ghost_age: u32,
    pub nearby: Nearby<ChunkPos>,
    /// Something changed in or near these.
    stale: HashSet<ChunkPos>,
    log: LogReader,
    /// How many changes it has seen.
    changes: usize,
    /// How many times it has asked.
    times: usize,
}

/// The chunks where stress may be different once a block is.
fn in_reach(at: IVec3) -> impl Iterator<Item = ChunkPos> {
    // Its own may be between those.
    const _: () = assert!(REACH <= SIZE);
    let by = [-REACH, 0, REACH];
    by.into_iter().flat_map(move |x| by.map(|z| ChunkPos::of_block(at.x + x, at.z + z)))
}

impl Stress {
    pub fn new(device: &wgpu::Device) -> Self {
        let (parts, cells) = (IVec3::new(CHUNKS, 1, CHUNKS), IVec3::new(SIZE, HEIGHT, SIZE));
        Self {
            center: IVec3::ZERO,
            ghost: Vec::new(),
            ghost_of: Default::default(),
            ghost_age: 0,
            nearby: Nearby::new(device, parts, cells, wgpu::TextureFormat::R8Unorm),
            stale: HashSet::default(),
            log: LogReader::default(),
            changes: 0,
            times: 0,
        }
    }

    /// While it's off. It's all out of date when it's next turned on.
    pub fn forget(&mut self, queue: &wgpu::Queue) {
        self.nearby.keep(queue, |_| false);
        self.stale.clear();
        self.ghost.clear();
        self.ghost_of = Default::default();
        self.log = LogReader::default();
    }

    /// Returns what to ask to catch up with the simulation.
    pub fn ask(&mut self, queue: &wgpu::Queue, sim: &Sim) -> Option<Question> {
        let changes = sim.world.changes_for(&mut self.log);
        for change in changes {
            self.stale.extend(in_reach(change.at));
        }
        self.changes += changes.len();

        let here = ChunkPos::containing(sim.player.pos);
        self.center = IVec3::new(here.x, 0, here.z);
        let around = -CHUNKS / 2..CHUNKS / 2;
        let near = grid(around.clone(), around.clone()).map(|(x, z)| ChunkPos::new(here.x + x, here.z + z));
        let mut near: Vec<_> = near.filter(|&pos| sim.world.chunk(pos).is_some()).collect();
        near.sort_by_key(|pos| (pos.distance_squared(here), pos.x, pos.z));
        self.nearby.keep(queue, |pos| near.contains(pos));
        self.stale.retain(|pos| near.contains(pos));

        // It's slow, so only one thing at a time.
        self.times += 1;
        if self.times.is_multiple_of(2) && self.is_ghost_outdated(sim) {
            return Some(Question::StressOfPlacing);
        }
        // Any that changed, or else any that's missing, or else the next in turn, as snow isn't in the log.
        let changed = near.iter().find(|pos| self.stale.contains(pos));
        let missing = || near.iter().find(|&&pos| !self.nearby.has(pos));
        let turn = || near.get(self.times / TURN_TIMES % near.len().max(1));
        let is_turn = self.times.is_multiple_of(TURN_TIMES);
        let pos = *changed.or_else(missing).or_else(|| turn().filter(|_| is_turn))?;
        self.stale.remove(&pos);
        Some(Question::Stress(pos))
    }

    pub fn learn(&mut self, queue: &wgpu::Queue, answer: &Answer) {
        match answer {
            Answer::Stress(pos, stresses) => self.nearby.put(queue, *pos, &cells(stresses)),
            Answer::StressOfPlacing(blocks, stress) => self.ghost = ghost(blocks, byte(*stress)),
            _ => {}
        }
    }

    /// Whether something is about to be placed whose stress may have changed. If nothing is, what was shown goes away.
    fn is_ghost_outdated(&mut self, sim: &Sim) -> bool {
        let of = (sim.placing(), self.changes);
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
        vertex.level[2] = stress;
    }
    ghost
}

fn byte(stress: f32) -> u8 {
    (stress.min(1.0) * 255.0).round() as u8
}

/// What the texture has for each cell of a chunk.
fn cells(stresses: &Places<IVec3, f32>) -> Vec<u8> {
    let mut cells = vec![0; (SIZE * SIZE * HEIGHT) as usize];
    for (p, &stress) in stresses.iter().filter(|(p, _)| (0..HEIGHT).contains(&p.y)) {
        let (x, z) = in_chunk(p.x, p.z);
        cells[((z * HEIGHT + p.y) * SIZE + x) as usize] = byte(stress);
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::grid::grid;

    #[test]
    fn a_change_is_noticed_in_every_chunk_that_it_reaches() {
        for at in (0..SIZE).map(|v| IVec3::new(v, 60, SIZE - 1 - v)) {
            let found: HashSet<_> = in_reach(at).collect();
            let reached = grid(-REACH..=REACH, -REACH..=REACH);
            let reached: HashSet<_> = reached.map(|(x, z)| ChunkPos::of_block(at.x + x, at.z + z)).collect();
            assert!(found == reached, "{at}");
        }
    }
}
