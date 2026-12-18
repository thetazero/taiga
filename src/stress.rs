//! The stress view: how close blocks are to falling, for the shader, and the block that's about to be placed.

use crate::mesh::{self, Vertex};
use crate::sight::Nearby;
use glam::{IVec3, Vec3};
use taiga_sim::chunk::{ChunkPos, HEIGHT, SIZE, in_chunk};
use taiga_sim::news::{Answer, Question};
use taiga_sim::places::Places;
use taiga_sim::{Block, Sim};

/// How many chunks around the player it sees, along x and z. Past them, nothing shows any.
pub const CHUNKS: i32 = 8;
/// How many times until what's about to be placed is looked at again, though nothing seems to have changed.
const GHOST_TIMES: u32 = 5;
/// How many times it asks until it does so about all of it again, about 10 times a second.
const EVERY: usize = 6;
/// How many chunks away from the player stress is known.
const KNOWN: i32 = 2;

pub struct Stress {
    /// The chunk that the player is in, with a y of 0.
    pub center: IVec3,
    /// What's about to be placed.
    pub ghost: Vec<Vertex>,
    /// That, and how much of the world's log there was then.
    ghost_of: (Vec<(IVec3, Block)>, usize),
    ghost_age: u32,
    pub nearby: Nearby<ChunkPos>,
    /// How many times it has asked.
    times: usize,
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
            times: 0,
        }
    }

    /// While it's off. It's all out of date when it's next turned on.
    pub fn forget(&mut self, queue: &wgpu::Queue) {
        self.nearby.keep(queue, |_| false);
        self.ghost.clear();
        self.ghost_of = Default::default();
    }

    /// Returns what to ask to catch up with the simulation.
    pub fn ask(&mut self, queue: &wgpu::Queue, sim: &Sim) -> Vec<Question> {
        let here = ChunkPos::containing(sim.player.pos);
        self.center = IVec3::new(here.x, 0, here.z);
        // What's solved is around where the player was a little ago.
        let around = -KNOWN - 1..=KNOWN + 1;
        let near = around.clone().flat_map(|x| around.clone().map(move |z| ChunkPos::new(here.x + x, here.z + z)));
        let near: Vec<_> = near.filter(|&pos| sim.world.chunk(pos).is_some()).collect();
        self.nearby.keep(queue, |pos| near.contains(pos));

        // All of it together, so that what's seen is of one time.
        self.times += 1;
        let mut questions = Vec::new();
        if self.times % EVERY == 1 {
            questions.extend(near.into_iter().map(Question::Stress));
        }
        if self.is_ghost_outdated(sim) {
            questions.push(Question::StressOfPlacing);
        }
        questions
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
    pub const UPDATES: i32 = 2 * EVERY as i32;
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

/// What the texture has for each cell of a chunk.
fn cells(stresses: &Places<IVec3, f32>) -> Vec<u8> {
    let mut cells = vec![0; (SIZE * SIZE * HEIGHT) as usize];
    for (p, &stress) in stresses.iter().filter(|(p, _)| (0..HEIGHT).contains(&p.y)) {
        let (x, z) = in_chunk(p.x, p.z);
        cells[((z * HEIGHT + p.y) * SIZE + x) as usize] = byte(stress);
    }
    cells
}
