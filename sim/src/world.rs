use crate::Block;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::generate::{self, WATER_LEVEL};
use glam::Vec3;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// The loaded chunks around the player. Others are generated in the background.
pub struct World {
    seed: u32,
    load_radius: i32,
    chunks: HashMap<ChunkPos, Arc<Chunk>>,
    /// Asked of the generator threads, but not back yet.
    pending: HashSet<ChunkPos>,
    requests: Sender<ChunkPos>,
    generated: Receiver<(ChunkPos, Chunk)>,
    center: Option<ChunkPos>,
    /// Still to be asked for, farthest first.
    wanted: Vec<ChunkPos>,
}

const GENERATOR_THREADS: usize = 3;
/// Few enough that the nearest chunks still come first when the player moves.
const MAX_PENDING: usize = 24;

impl World {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        let (requests, request_rx) = channel::<ChunkPos>();
        let (generated_tx, generated) = channel();
        let request_rx = Arc::new(Mutex::new(request_rx));
        for _ in 0..GENERATOR_THREADS {
            let (rx, tx) = (request_rx.clone(), generated_tx.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok(pos) = rx.lock().unwrap().recv() else { break };
                    if tx.send((pos, generate::generate(seed, pos))).is_err() {
                        break;
                    }
                }
            });
        }
        Self {
            seed,
            load_radius,
            chunks: HashMap::new(),
            pending: HashSet::new(),
            requests,
            generated,
            center: None,
            wanted: Vec::new(),
        }
    }

    pub fn load_radius(&self) -> i32 {
        self.load_radius
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Arc<Chunk>> {
        self.chunks.get(&pos)
    }

    /// The block at a position; `None` where the world isn't loaded.
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<Block> {
        let chunk = self.chunks.get(&ChunkPos::of_block(x, z))?;
        if !(0..HEIGHT).contains(&y) {
            return Some(Block::Air);
        }
        Some(chunk.get(x.rem_euclid(SIZE), y, z.rem_euclid(SIZE)))
    }

    /// Whether the player is stopped here. What isn't loaded, and what's below
    /// the world, stops them, so they can't fall out of it.
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        y < 0 || self.block(x, y, z).is_none_or(Block::is_solid)
    }

    /// Load and unload chunks around the player. Doesn't block.
    pub fn stream(&mut self, center: ChunkPos) {
        // A margin, so that going back and forth doesn't regenerate chunks.
        let keep = (self.load_radius + 2).pow(2);
        while let Ok((pos, chunk)) = self.generated.try_recv() {
            self.pending.remove(&pos);
            if pos.distance_squared(center) <= keep {
                self.chunks.insert(pos, Arc::new(chunk));
            }
        }
        if self.center != Some(center) {
            self.center = Some(center);
            self.chunks.retain(|pos, _| pos.distance_squared(center) <= keep);
            self.wanted = center.within(self.load_radius);
            self.wanted.reverse();
        }
        while self.pending.len() < MAX_PENDING {
            let Some(pos) = self.wanted.pop() else { break };
            if !self.chunks.contains_key(&pos) && self.pending.insert(pos) {
                self.requests.send(pos).expect("the generator threads outlive the world");
            }
        }
    }

    /// Whether everything within the load radius is loaded.
    pub fn is_settled(&self) -> bool {
        self.wanted.is_empty() && self.pending.is_empty()
    }

    /// Load the chunks around a column right now, and return where to stand in it.
    pub fn prepare(&mut self, x: i32, z: i32) -> Vec3 {
        let center = ChunkPos::of_block(x, z);
        for pos in center.within(2) {
            let seed = self.seed;
            self.chunks.entry(pos).or_insert_with(|| Arc::new(generate::generate(seed, pos)));
        }
        let top = self.chunks[&center].top(x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        Vec3::new(x as f32 + 0.5, top as f32 + 1.0, z as f32 + 0.5)
    }

    /// Find somewhere to start: dry, open ground near the origin.
    pub(crate) fn prepare_spawn(&mut self) -> Vec3 {
        for i in 0..4000 {
            // A spiral outwards.
            let (angle, r) = (i as f32 * 2.4, (i as f32).sqrt() * 8.0);
            let (x, z) = ((angle.cos() * r) as i32, (angle.sin() * r) as i32);
            let ground = generate::ground(self.seed, x, z);
            if !(WATER_LEVEL + 2..WATER_LEVEL + 10).contains(&ground) {
                continue;
            }
            let spawn = self.prepare(x, z);
            if spawn.y as i32 == ground + 1 {
                return spawn;
            }
        }
        self.prepare(0, 0)
    }
}
