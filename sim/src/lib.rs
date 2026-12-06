//! The simulation: blocks, the world and the player, and what keeps them alive. It knows nothing about
//! graphics; the renderer reads it.

pub mod block;
pub mod chunk;
pub mod generate;
pub mod hands;
pub mod heat;
pub mod item;
pub mod noise;
pub mod player;
pub mod rocks;
mod save;
pub mod vitals;
pub mod world;

pub use block::Block;
pub use chunk::{Chunk, ChunkPos};
pub use hands::{Hands, Target};
pub use heat::Heat;
pub use item::{Inventory, Item, RECIPES};
pub use player::{Input, Player};
pub use vitals::Vitals;
pub use world::World;

use glam::IVec3;
use std::collections::HashMap;

/// Simulation steps per second.
pub const TICK_RATE: f32 = 60.0;
pub const TICK: f32 = 1.0 / TICK_RATE;

/// Length of a day, in seconds.
pub const DAY: f64 = 16.0 * 60.0;
/// The time of day the player starts.
const MORNING: f64 = 10.0 / 24.0 * DAY;
/// Ticks between updates of rooms and their temperatures.
const HEAT_TICKS: u32 = 15;

pub struct Sim {
    pub world: World,
    pub player: Player,
    /// Seconds since midnight before the first day.
    pub time: f64,
    pub vitals: Vitals,
    pub inventory: Inventory,
    pub heat: Heat,
    pub hands: Hands,
    /// Campfires that are burning, and for how many more seconds.
    pub fires: HashMap<IVec3, f32>,
    /// What the player died of, if they're dead.
    pub death: Option<&'static str>,
    ticks: u32,
}

impl Sim {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        let mut world = World::new(seed, load_radius);
        let player = Player::at(world.prepare_spawn());
        Self::empty(world, player)
    }

    fn empty(world: World, player: Player) -> Self {
        Self {
            world,
            player,
            time: MORNING,
            vitals: Vitals::default(),
            inventory: Inventory::default(),
            heat: Heat::default(),
            hands: Hands::default(),
            fires: HashMap::new(),
            death: None,
            ticks: 0,
        }
    }

    /// The time of day, from 0 up to 24.
    pub fn hour(&self) -> f32 {
        (self.time.rem_euclid(DAY) / DAY * 24.0) as f32
    }

    /// Starting from 1.
    pub fn day(&self) -> u32 {
        (self.time / DAY) as u32 + 1
    }

    /// Advance by one `TICK`.
    pub fn tick(&mut self, input: &Input) {
        if self.death.is_some() {
            self.player.previous_pos = self.player.pos;
            self.world.stream(ChunkPos::containing(self.player.pos));
            return;
        }
        self.time += f64::from(TICK);
        self.player.tick(&self.world, input);
        self.world.stream(ChunkPos::containing(self.player.pos));
        self.use_hands(input);
        self.burn();
        if self.ticks.is_multiple_of(HEAT_TICKS) {
            let head = self.player.pos.floor().as_ivec3() + IVec3::Y;
            let hour = self.hour();
            self.heat.tick(&self.world, head, self.fires.keys().copied(), hour, HEAT_TICKS as f32 * TICK);
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.heat.in_water = self.player.in_water(&self.world);
        let smoke = self.heat.room().is_ok_and(|room| room.is_smoky());
        let running = input.run && input.walk != glam::Vec2::ZERO;
        self.death = self.vitals.tick(self.heat.felt(), smoke, running);
    }

    fn burn(&mut self) {
        let world = &mut self.world;
        self.fires.retain(|&p, fuel| {
            *fuel -= TICK;
            if *fuel <= 0.0 {
                world.set(p, Block::Campfire);
            }
            *fuel > 0.0
        });
    }

    /// After dying: start again the next morning, with nothing, in the same world.
    pub fn respawn(&mut self) {
        self.player = Player::at(self.world.prepare_spawn());
        self.vitals = Vitals::default();
        self.inventory = Inventory::default();
        self.heat = Heat::default();
        self.hands = Hands::default();
        self.death = None;
        let days = ((self.time - MORNING) / DAY).floor() + 1.0;
        self.time = days * DAY + MORNING;
    }
}
