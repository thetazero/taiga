//! The simulation: blocks, the world and the player. It knows nothing about
//! graphics; the renderer reads it.

pub mod block;
pub mod chunk;
pub mod generate;
pub mod noise;
pub mod player;
pub mod world;

pub use block::Block;
pub use chunk::{Chunk, ChunkPos};
pub use player::{Input, Player};
pub use world::World;

/// Simulation steps per second.
pub const TICK_RATE: f32 = 60.0;
pub const TICK: f32 = 1.0 / TICK_RATE;

pub struct Sim {
    pub world: World,
    pub player: Player,
}

impl Sim {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        let mut world = World::new(seed, load_radius);
        let player = Player::at(world.prepare_spawn());
        Self { world, player }
    }

    /// Advance by one `TICK`.
    pub fn tick(&mut self, input: &Input) {
        self.player.tick(&self.world, input);
        self.world.stream(ChunkPos::containing(self.player.pos));
    }
}
