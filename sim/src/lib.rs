//! The simulation: blocks, the world and the player, and what keeps them alive. It knows nothing about
//! graphics; the renderer reads it.

pub mod animals;
pub mod block;
mod body;
pub mod chunk;
pub mod generate;
pub mod grass;
pub mod hands;
pub mod heat;
pub mod item;
pub mod noise;
mod paths;
pub mod player;
pub mod rocks;
mod save;
pub mod snow;
pub mod vitals;
mod water;
pub mod world;

pub use animals::{Animal, Animals};
pub use block::Block;
pub use chunk::{Chunk, ChunkPos};
pub use hands::{Hands, Target};
pub use heat::Heat;
pub use item::{HOTBAR, Inventory, Item, RECIPES, SLOTS};
pub use player::{Input, Player};
pub use save::saved_day;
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
    pub animals: Animals,
    /// Campfires that are burning, and for how many more seconds.
    pub fires: HashMap<IVec3, f32>,
    /// What the player died of, if they're dead.
    pub death: Option<&'static str>,
    /// The loose snow under the player's feet.
    treading: Option<IVec3>,
    ticks: u32,
}

/// The day that a `Sim::time` is on, starting from 1.
fn day(time: f64) -> u32 {
    (time / DAY) as u32 + 1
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
            animals: Animals::default(),
            fires: HashMap::new(),
            death: None,
            treading: None,
            ticks: 0,
        }
    }

    /// The time of day, from 0 up to 24.
    pub fn hour(&self) -> f32 {
        (self.time.rem_euclid(DAY) / DAY * 24.0) as f32
    }

    /// Starting from 1.
    pub fn day(&self) -> u32 {
        day(self.time)
    }

    /// Advance by one `TICK`.
    pub fn tick(&mut self, input: &Input) {
        if self.death.is_some() {
            self.hold_still();
            self.world.stream(ChunkPos::containing(self.player.pos));
            return;
        }
        self.time += f64::from(TICK);
        // Before the player moves, so that they're never left inside of it.
        let cold = heat::outdoors(self.hour(), 0.0, self.snowfall(), self.world.snow_cover);
        self.world.change_snow(self.snowfall(), cold, TICK);
        self.world.age_grass(TICK);
        self.world.settle_snow(ChunkPos::containing(self.player.pos));
        self.player.tick(&self.world, input);
        self.world.stream(ChunkPos::containing(self.player.pos));
        self.tread();
        self.use_hands(input);
        self.tick_animals(input);
        self.burn();
        if self.ticks.is_multiple_of(HEAT_TICKS) {
            let head = self.player.pos.floor().as_ivec3() + IVec3::Y;
            let (hour, snowfall) = (self.hour(), self.snowfall());
            let fires = self.fires.keys().copied();
            self.heat.tick(&self.world, head, fires, (hour, snowfall), HEAT_TICKS as f32 * TICK);
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.heat.in_water = self.player.in_water(&self.world);
        let smoke = self.heat.room().is_ok_and(|room| room.is_smoky());
        let running = input.run && input.walk != glam::Vec2::ZERO;
        self.death = if self.vitals.health <= 0.0 {
            Some(animals::KILLED_BY_WOLVES)
        } else {
            self.vitals.tick(self.heat.felt(), smoke, running)
        };
    }

    /// For drawing while time stands still.
    pub fn hold_still(&mut self) {
        self.player.previous_pos = self.player.pos;
        self.animals.hold_still();
    }

    /// How hard it's snowing, 0 to 1.
    pub fn snowfall(&self) -> f32 {
        snow::snowfall(self.world.seed(), self.time)
    }

    /// Pack the snow that the player walks over, as they step off it.
    fn tread(&mut self) {
        let on = self.player.on_ground.then(|| self.player.snow_underfoot(&self.world)).flatten();
        let on = on.map(|(p, _)| p);
        if let Some(p) = self.treading
            && self.treading != on
            && let Some((layers, false)) = self.world.at(p).and_then(Block::snow)
            && !self.world.at(p + IVec3::Y).is_some_and(Block::is_snow)
        {
            self.world.set(p, Block::of_snow(block::trodden(layers), true));
        }
        self.treading = on;
    }

    fn burn(&mut self) {
        let world = &mut self.world;
        self.fires.retain(|&p, fuel| {
            // Put out by water.
            if world.at(p).is_some_and(|b| b != Block::LitCampfire) {
                return false;
            }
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
        self.animals.reset();
        self.death = None;
        self.treading = None;
        let days = ((self.time - MORNING) / DAY).floor() + 1.0;
        self.time = days * DAY + MORNING;
    }
}
