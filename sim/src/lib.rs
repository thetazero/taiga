//! The simulation: blocks, the world and the player, and what keeps them alive. It knows nothing about
//! graphics; the renderer reads it.

pub mod action;
pub mod animals;
mod beavers;
pub mod bees;
pub mod bellows;
mod birds;
pub mod block;
pub mod boats;
mod body;
mod bow;
pub mod burrows;
mod by_chunk;
pub mod caves;
pub mod chests;
pub mod chunk;
pub mod client;
pub mod climate;
pub mod copper;
mod courses;
pub mod crops;
mod drops;
pub mod ecology;
pub mod felled;
mod fish;
pub mod fishing;
pub mod flowers;
pub mod food;
pub mod forage;
mod geese;
pub mod generate;
pub mod grass;
mod ground;
pub mod hands;
pub mod hash;
pub mod heat;
pub mod house;
pub mod ice;
pub mod item;
mod lakes;
pub mod land;
pub mod litter;
mod load;
pub mod lodges;
pub mod made;
mod metal;
mod mountains;
pub mod nests;
pub mod news;
pub mod noise;
mod paths;
pub mod player;
mod raptors;
pub mod rivers;
mod salmon;
pub mod saplings;
pub mod save;
mod senses;
pub mod server;
pub mod shape;
pub mod sleds;
mod sleep;
mod slides;
pub mod snow;
pub mod sound;
mod spear;
pub mod species;
mod store;
pub mod structure;
mod terrain;
pub mod torches;
pub mod torus;
mod trees;
pub mod vitals;
pub mod water;
mod waypoints;
pub mod wind;
mod wire;
pub mod world;
pub mod worlds;
pub mod young;

pub use action::{Action, Move};
pub use animals::{Animal, Animals};
pub use block::Block;
pub use boats::Boat;
pub use chests::{CHEST_HOLDS, CHEST_SLOTS, Chest};
pub use chunk::{Chunk, ChunkPos};
pub use client::Client;
pub use climate::{Season, Weather};
pub use crops::Crop;
pub use drops::Drop;
pub use felled::Notch;
pub use fishing::Line;
pub use hands::{Hands, Target};
pub use heat::Heat;
pub use house::{House, Spot};
pub use item::{
    ALL_SLOTS, CHEST_FROM, CLOTHES, CLOTHES_FROM, Cure, FUR_CLOTHES, Group, HOTBAR, Inventory, Item, LIT_TORCH, Meat,
    OFF_HAND, ON_CURSOR, RECIPES, Recipe, SLOTS, TORCH,
};
pub use land::Land;
pub use metal::{Metal, Tool};
pub use player::{Input, Player};
pub use saplings::Stage;
pub use save::{Save, Snapshot};
pub use sleds::Sled;
pub use sleep::Sleep;
pub use sound::{Material, Noise, Sound};
pub use store::Store;
pub use structure::{Creak, FallingBlock};
pub use vitals::Vitals;
pub use waypoints::{Sign, Waypoint};
pub use world::World;

use crate::hash::{HashMap, HashSet};
use glam::{IVec2, IVec3};
use heat::Warm;
use std::sync::Arc;

/// Simulation steps per second.
pub const TICK_RATE: f32 = 60.0;
pub const TICK: f32 = 1.0 / TICK_RATE;

/// Length of a day, in seconds.
pub const DAY: f64 = 16.0 * 60.0;
/// How long before a fire's fuel runs out it starts to fade, and how long its coals last after that, in seconds.
pub const FADES: f32 = 30.0;
pub const COALS: f32 = 60.0;
/// The time of day the player starts.
pub const MORNING: f64 = 10.0 / 24.0 * DAY;
/// Ticks between updates of rooms and their temperatures.
const HEAT_TICKS: u32 = 15;
/// The middle of the player's body, from their feet.
const BODY: glam::Vec3 = glam::Vec3::new(0.0, 0.9, 0.0);

/// What's somewhere in the world, like fires and crates, has to be moved along with houses in `house.rs`.
pub struct Sim {
    pub world: World,
    pub player: Player,
    /// Seconds since midnight before the first day.
    pub time: f64,
    pub vitals: Vitals,
    /// Seconds since the player was last bitten, or hurt by a fall, a fire, smoke or what fell on them.
    pub since_hurt: f32,
    pub inventory: Inventory,
    pub heat: Heat,
    pub hands: Hands,
    pub animals: Animals,
    /// Campfires that are burning, and for how many more seconds. Those that are down to coals have less than 0,
    /// and are out at `-COALS`.
    pub fires: HashMap<IVec3, f32>,
    /// Fires that bellows blew on, and for how many more seconds that makes a difference.
    blown: HashMap<IVec3, f32>,
    /// Torches that have been put somewhere.
    pub torches: HashMap<IVec3, torches::Placed>,
    /// Barley that was sown.
    pub crops: HashMap<IVec3, Crop>,
    /// What's in the crates and on the racks that aren't empty.
    pub crates: HashMap<IVec3, food::Stored>,
    /// The chests that aren't empty.
    pub chests: HashMap<IVec3, Chest>,
    /// The one that the player has open. It's closed if they can't reach it anymore.
    pub open_chest: Option<IVec3>,
    pub sleds: Vec<Sled>,
    /// Nests of bees.
    pub hives: Vec<bees::Hive>,
    /// Where those have been looked for.
    searched: HashSet<ChunkPos>,
    /// The line of the fishing rod, while it's cast.
    pub line: Option<Line>,
    pub boats: Vec<Boat>,
    /// How far along a stroke of the paddle is, 0 to 1.
    paddled: f32,
    /// Items lying in the world.
    pub drops: Vec<Drop>,
    /// Blocks that nothing held up anymore, until they land.
    pub falling_blocks: Vec<FallingBlock>,
    /// What's overloaded.
    pub creaks: Vec<Creak>,
    /// Where and when something that was overloaded last broke off.
    last_fall: Option<(IVec3, f64)>,
    /// Whether things fall if they aren't held up well enough.
    pub collapses: bool,
    /// Whether water flows.
    pub flows: bool,
    /// How many winters the player got through.
    pub winters: u32,
    /// Whether they only just did. Time stands still until they `carry_on`.
    pub won: bool,
    /// What the player died of, if they're dead.
    pub death: Option<&'static str>,
    /// What made a sound in the last tick.
    pub noises: Vec<Noise>,
    /// How far the player has walked since their last step.
    stride: f32,
    /// Set while the player is asleep.
    pub sleep: Option<Sleep>,
    /// The head of the bed the player last placed or used.
    bed: Option<IVec3>,
    /// What the player marked on the map.
    pub waypoints: Vec<Waypoint>,
    /// Where the player died, along x and z.
    pub deaths: Vec<IVec2>,
    /// The loose snow under the player's feet.
    treading: Option<IVec3>,
    /// Where everything has the coordinates that are the closest to the player.
    window: torus::Window,
    /// What the wind moves.
    moved: wind::Moved,
    ticks: u32,
}

/// The day that a `Sim::time` is on, starting from 1.
fn day(time: f64) -> u32 {
    (time / DAY) as u32 + 1
}

impl Sim {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        Self::on_land(Arc::new(Land::new(seed)), load_radius)
    }

    pub(crate) fn on_land(land: Arc<Land>, load_radius: i32) -> Self {
        let mut world = World::on_land(land, load_radius);
        let player = Player::at(world.prepare_spawn(IVec2::ZERO));
        Self::empty(world, player)
    }

    fn empty(world: World, player: Player) -> Self {
        let animals = Animals::new(world.land.clone());
        Self {
            world,
            player,
            time: MORNING,
            vitals: Vitals::default(),
            since_hurt: f32::MAX,
            inventory: Inventory::default(),
            heat: Heat::default(),
            hands: Hands::default(),
            animals,
            fires: HashMap::default(),
            blown: HashMap::default(),
            torches: HashMap::default(),
            crops: HashMap::default(),
            crates: HashMap::default(),
            chests: HashMap::default(),
            open_chest: None,
            sleds: Vec::new(),
            hives: Vec::new(),
            searched: HashSet::default(),
            line: None,
            boats: Vec::new(),
            paddled: 0.0,
            drops: Vec::new(),
            falling_blocks: Vec::new(),
            creaks: Vec::new(),
            last_fall: None,
            collapses: true,
            flows: true,
            winters: 0,
            won: false,
            death: None,
            noises: Vec::new(),
            stride: 0.0,
            sleep: None,
            bed: None,
            waypoints: Vec::new(),
            deaths: Vec::new(),
            treading: None,
            window: torus::Window::default(),
            moved: wind::Moved::default(),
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
        self.noises.clear();
        self.tick_chest();
        if self.death.is_some() || self.won {
            self.hold_still();
            self.world.stream(ChunkPos::containing(self.player.pos));
            return;
        }
        let input = &self.rest(input);
        let health = self.vitals.health;
        let season = self.season();
        self.time += f64::from(TICK);
        self.world.time = self.time;
        // Before the player moves, so that they're never left inside of it.
        let weather = self.weather();
        self.world.change_snow(&weather, &self.heat);
        self.world.settle_snow();
        self.world.age_grass(&weather);
        if season == Season::Winter {
            self.world.wither();
        }
        let falling = if self.player.on_ground { 0.0 } else { -self.player.velocity.y };
        self.walk(input);
        self.turn();
        self.step_into_boat(input);
        self.tick_sleds();
        self.tick_boats(input);
        self.since_hurt += TICK;
        self.fall_through_ice();
        self.strain_ice();
        let fell_to_death = self.land();
        self.hear_steps(falling, input.run);
        self.world.stream(ChunkPos::containing(self.player.pos));
        if self.flows {
            self.world.tick_water(ChunkPos::containing(self.player.pos), self.ticks);
        }
        self.drop_sticks();
        self.tick_trees();
        self.tread();
        if self.sleep.is_none() {
            self.use_hands(input);
        }
        self.tick_fishing();
        self.tick_animals(input);
        self.tick_bees();
        let crushed = self.tick_structures();
        self.tick_drops();
        self.tick_wind();
        self.burn();
        self.tick_torches();
        if self.ticks.is_multiple_of(HEAT_TICKS) {
            let head = self.player.pos.floor().as_ivec3() + IVec3::Y;
            let weather = self.weather();
            let warm: Vec<_> = self.warm().collect();
            let fires: Vec<_> = self.fires.keys().map(|&p| (p, self.burns(p))).collect();
            let fires = fires.into_iter();
            self.heat.tick(&self.world, head, fires, &warm, &weather, HEAT_TICKS as f32 * TICK);
            self.heat.radiation = self.heat.radiation_at(&self.world, self.player.pos + BODY);
            self.warm_water();
            self.melt_ice();
            self.know_far_ground();
            self.tick_crops(HEAT_TICKS as f32 * TICK);
            self.spoil_food(HEAT_TICKS as f32 * TICK);
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.heat.in_water = self.player.in_water(&self.world);
        if self.heat.in_water {
            self.heat.water = self.temperature(self.player.waist());
        }
        self.heat.rained_on = if self.is_under_roof() { 0.0 } else { self.rain() };
        let smoke = self.heat.chokes(self.player.pos.floor().as_ivec3() + IVec3::Y);
        let burning = self.player.in_fire(&self.world);
        if burning || smoke {
            self.since_hurt = 0.0;
        }
        // They last as long as they're of use.
        if self.ticks.is_multiple_of(TICK_RATE as u32) && self.heat.felt() < vitals::COMFORTABLE {
            let tore = self.inventory.wear_clothes();
            if tore {
                self.make_noise(Sound::Tear, self.player.pos + glam::Vec3::Y);
            }
        }
        let exertion = match input.walk {
            glam::Vec2::ZERO => 0.0,
            _ => load::effort(self.player.load + self.player.pull) + if input.run { 0.8 } else { 0.0 },
        };
        self.death = if fell_to_death {
            Some(vitals::FELL)
        } else if crushed {
            Some(vitals::CRUSHED)
        } else if self.vitals.health <= 0.0 {
            Some(self.animals.bitten_by)
        } else {
            self.vitals.tick(self.warming(), burning, smoke, exertion)
        };
        if self.death.is_some() {
            let p = self.player.pos.floor().as_ivec3();
            self.deaths.push(IVec2::new(p.x, p.z));
        }
        if self.death.is_none() && season == Season::Winter && self.season() == Season::Spring {
            self.winters += 1;
            self.won = true;
        }
        self.wake(health);
    }

    /// All of a tick that a client does too, before it's told: move the player, unless they sit in a boat.
    pub(crate) fn walk(&mut self, input: &Input) {
        self.player.load = self.inventory.load();
        self.player.tick(&self.world, input);
    }

    /// After getting through a winter: keep playing.
    pub fn carry_on(&mut self) {
        self.won = false;
    }

    pub fn season(&self) -> Season {
        climate::season(self.time)
    }

    pub fn weather(&self) -> Weather {
        Weather::new(self.world.seed(), self.time)
    }

    /// How fast the player warms up, per second. Less than 0 is getting colder.
    pub fn warming(&self) -> f32 {
        vitals::warming(self.heat.felt(), self.inventory.heat_lost())
    }

    /// How hard it's storming where the player is, 0 to 1.
    pub fn storm(&self) -> f32 {
        self.weather().at(self.player.pos).storm
    }

    /// How much worse than the mildest storms it is there, 0 to 1.
    pub fn severity(&self) -> f32 {
        self.weather().at(self.player.pos).severity
    }

    /// For drawing while time stands still.
    pub fn hold_still(&mut self) {
        self.player.previous_pos = self.player.pos;
        self.animals.hold_still();
        self.hands.hold_still();
        self.sleds.iter_mut().for_each(Sled::hold_still);
        self.line.iter_mut().for_each(Line::hold_still);
        self.boats.iter_mut().for_each(Boat::hold_still);
        self.drops.iter_mut().for_each(Drop::hold_still);
        self.falling_blocks.iter_mut().for_each(FallingBlock::hold_still);
        self.moved.hold_still();
    }

    /// How hard it's snowing where the player is, 0 to 1.
    pub fn snowfall(&self) -> f32 {
        self.weather().at(self.player.pos).snowfall
    }

    /// How hard it's raining where the player is, 0 to 1, even if it doesn't reach them.
    pub fn rain(&self) -> f32 {
        self.weather().at(self.player.pos).rain
    }

    /// Whether something over the player's head keeps rain off them. Trees do too.
    pub fn is_under_roof(&self) -> bool {
        self.is_covered(self.player.pos.floor().as_ivec3() + IVec3::Y)
    }

    /// Whether something over a cell keeps rain out of it.
    fn is_covered(&self, p: IVec3) -> bool {
        let within = |v: i32| v.rem_euclid(chunk::SIZE);
        let chunk = self.world.chunk(ChunkPos::of_block(p.x, p.z));
        chunk.is_some_and(|c| c.top(within(p.x), within(p.z)) > p.y)
    }

    /// Hurt the player if they just landed too hard. Returns whether that killed them.
    fn land(&mut self) -> bool {
        let damage = vitals::fall_damage(self.player.fell, self.player.snow_depth(&self.world));
        if damage > 0.0 {
            self.vitals.health = (self.vitals.health - damage).max(0.0);
            self.since_hurt = 0.0;
        }
        damage > 0.0 && self.vitals.health <= 0.0
    }

    /// Pack the snow that the player walks over, as they step off it.
    fn tread(&mut self) {
        let on = self.player.on_ground.then(|| self.player.snow_underfoot(&self.world)).flatten();
        let on = on.map(|(p, _)| p);
        if let Some(p) = self.treading
            && self.treading != on
        {
            self.world.pack_snow(p, load::sinks(self.player.load));
        }
        self.treading = on;
    }

    fn burn(&mut self) {
        self.settle_fires();
        let (world, blown) = (&mut self.world, &self.blown);
        self.fires.retain(|&p, fuel| {
            // Put out by water.
            if world.at(p).is_some_and(|b| b.fire() == 0.0) {
                return false;
            }
            let before = world.at(p).unwrap_or(Block::of_fire(*fuel));
            *fuel -= TICK * bellows::burns(blown, p);
            let block = Block::of_fire(*fuel);
            if block != before {
                world.set(p, block);
            }
            block != Block::Campfire
        });
    }

    /// What gives off heat, besides fires.
    fn warm(&self) -> impl Iterator<Item = Warm> {
        let head = self.player.pos.floor().as_ivec3() + IVec3::Y;
        let player = Warm { pos: head, heat: heat::PLAYER_HEAT, flame: None, in_burrow: false };
        // Held up next to the head.
        let held = (head, self.held_flame(), self.player.pos + glam::Vec3::Y * 1.5);
        let torches = self.torches.iter().map(|(&p, t)| (p, t.flame(), p.as_vec3() + 0.5));
        let torches = std::iter::once(held).chain(torches).map(|(pos, flame, at)| Warm {
            pos,
            heat: heat::TORCH_HEAT * flame,
            flame: Some(at),
            in_burrow: false,
        });
        let animals = self.animals.all.iter().filter(|a| a.health > 0.0).map(|a| {
            let pos = (a.pos + glam::Vec3::Y * a.size().1 / 2.0).floor().as_ivec3();
            let in_burrow = self.animals.burrows.iter().any(|b| b.way.contains(&pos));
            Warm { pos, heat: a.kind.heat() * a.life.size(), flame: None, in_burrow }
        });
        std::iter::once(player).chain(torches).chain(animals).filter(|w| w.heat > 0.0)
    }

    /// How high the flames of a fire are, 0 to 1. Coals have none.
    pub fn flames(&self, fire: IVec3) -> f32 {
        self.fires.get(&fire).map_or(0.0, |fuel| (fuel / FADES).clamp(0.0, 1.0))
    }

    /// After dying: drop everything there, and start again in the same world, at the same time, by the bed if
    /// there is one.
    pub fn respawn(&mut self) {
        self.take_in_line();
        self.drop_inventory();
        let pos = self.by_bed().unwrap_or_else(|| self.world.prepare_spawn(self.window.start()));
        self.player = Player::at(pos);
        self.vitals = Vitals::default();
        self.since_hurt = f32::MAX;
        self.hands = Hands::default();
        self.sleds.iter_mut().for_each(|sled| sled.pulled = false);
        self.boats.iter_mut().for_each(|boat| (boat.dragged, boat.rower) = (None, None));
        self.death = None;
        self.sleep = None;
        self.treading = None;
    }
}
