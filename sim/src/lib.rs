//! The simulation: blocks, the world and the player, and what keeps them alive. It knows nothing about
//! graphics; the renderer reads it.

pub mod action;
pub mod advancements;
mod ahead;
pub mod animals;
mod antlers;
#[cfg(test)]
mod around;
#[cfg(test)]
mod bandwidth;
mod beavers;
pub mod beds;
pub mod bees;
pub mod bellows;
mod birds;
mod blows;
pub mod boats;
mod bow;
pub mod burrows;
mod carcasses;
mod cave_life;
pub mod census;
mod chairs;
pub mod character;
pub mod chat;
pub mod chests;
pub mod chunk_manager;
pub mod client;
mod cold;
mod cones;
pub mod cover;
pub mod crash;
pub mod crops;
mod currents;
mod damage;
mod dark;
pub mod death;
mod digging;
mod doze;
pub mod dragons;
pub mod driving;
mod drops;
mod eating;
pub mod ecology;
pub mod engines;
pub mod entities;
pub mod faces;
mod feeding;
pub mod fires;
mod fish;
pub mod fishing;
mod flaps;
pub mod flowers;
pub mod food;
pub mod forage;
pub mod forge_doors;
mod geese;
mod giants;
pub mod grass;
pub mod hands;
pub mod hardcore;
pub mod hearing;
pub mod heat;
mod herding;
mod hindsight;
pub mod hitboxes;
pub mod ice;
pub mod inventory;
mod jobs;
pub mod kept;
mod key;
mod kicks;
pub mod kills;
pub mod ladders;
pub mod land;
mod limits;
mod lists;
pub mod litter;
mod load;
pub mod lodges;
pub mod made;
pub mod methods;
pub mod metrics;
mod milk;
mod mowing;
mod names;
mod nearby;
pub mod nests;
pub(crate) mod net;
mod newcomers;
pub mod news;
pub mod opening;
pub mod ops;
mod pace;
mod paths;
pub mod plants;
pub mod player;
pub mod players;
pub mod populations;
pub mod rails;
mod raptors;
pub mod rarogs;
pub mod rate;
mod reeds;
pub mod regions;
mod rejoin;
mod rest;
mod riding;
pub mod rules;
pub mod saplings;
pub mod save;
pub mod schematic;
mod seats;
mod senses;
pub mod server;
pub mod shape;
mod shields;
pub mod signs;
mod skies;
pub mod skis;
pub mod sleds;
mod sleep;
mod slides;
mod small;
pub mod snow;
mod soil;
mod soils;
pub mod songs;
pub mod sound;
pub mod sources;
mod spear;
pub mod species;
pub mod spiders;
mod squirrels;
mod standoff;
pub mod stats;
mod store;
pub mod stress;
pub mod sun;
pub mod tables;
pub mod tally;
mod tame;
mod taming;
mod teams;
mod teeth;
mod thermal;
pub mod torches;
pub mod trains;
pub mod trapdoors;
mod trees;
mod turn;
pub mod turning;
mod turns;
mod twigs;
pub mod vitals;
pub mod walker;
pub mod water;
mod waypoints;
pub mod ways;
mod wild;
pub mod wind;
mod wool;
pub mod world;
pub mod worlds;
pub mod young;

pub use action::{Action, Move};
pub use advancements::Advancements;
pub use animals::{Animal, Animals};
pub use boats::Boat;
pub use character::Character;
pub use chests::{CHEST_SLOTS, Chest, OpenChest};
pub use client::{Client, Wait};
pub use crops::Crop;
pub use drops::Drop;
pub use entities::Entities;
pub use fishing::Line;
pub use hands::{Hands, Target};
pub use heat::Heat;
pub use inventory::{
    ALL_SLOTS, ARMOR, CHEST_FROM, CLOTHES_FROM, HOTBAR, Inventory, OFF_HAND, ON_CURSOR, SLOTS, worn_in,
};
pub use key::{Key, Me, keep_secret};
pub use land::Land;
pub use lists::{banned_file, ops_file};
pub use player::{Input, Player};
/// How far around players the game loads the world, in chunks.
pub const LOAD_RADIUS: i32 = 16;
/// How far players can see, in blocks. There's land that far around them, and clients are told what it looks like.
pub const FAR_VIEW: i32 = 2048;

pub use nearby::{Lookout, Nearby};
pub use net::{Guard, LONGEST_PASSWORD, NOT_LISTED, PORT, Refusal, fits_password};
pub use opening::{Crowd as Waiting, Opening, countdown};
pub use players::{Crowd, Person, PlayerId, Players, Someone, UNNAMED, Whereabouts};
pub use rules::Rules;
pub use saplings::Stage;
pub use save::{Save, Schematic, Snapshot};
pub use sleds::Sled;
pub use sleep::{Sleep, sleep_eye};
pub use sound::{Material, Noise, Sound};
pub use stats::{Stat, Stats};
pub use store::Store;
pub use stress::{Creak, FallingBlock};
use vitals::Dangers;
pub use vitals::Vitals;
pub use waypoints::{MAX_NAME, MOST_PUBLIC, Sign, Theirs, Waypoint};
pub use world::World;

// The seasons, the sun and the weather.
pub use taiga_climate as climate;
pub(crate) use taiga_climate::air;
pub use taiga_climate::{Forced, Season, Weather};

// The chunks, and what was there before anyone touched it. Making one is only for `ChunkManager`: see `taiga_chunks`.
pub use taiga_chunks::{
    areas, atlas, background, boulders, caves, changes, coal, copper, craters, depths, generate, geothermal, iron,
    lairs, lakes, mountains, overview, plan, rivers, rock, veins,
};
pub(crate) use taiga_chunks::{by_chunk, terrain, wire};

// How everything that moves bumps into blocks.
pub use taiga_entities::List;
pub(crate) use taiga_entities::{Apart, body, falling};
pub use taiga_entities::{Entity, is_entity};
pub(crate) use turn::Turn;

// What things are, with no world around them.
#[cfg(debug_assertions)]
pub(crate) use taiga_matter::by_seed;
pub use taiga_matter::food::CHEST_HOLDS;
pub use taiga_matter::{
    Bait, Berry, Block, Bush, CANDLE, CLOTHES, COALS, Chunk, ChunkPos, Cure, DAY, EggOf, FADES, FLAT_SIDES,
    FUR_CLOTHES, Flat, Group, Item, Keeps, LINEN_CLOTHES, LIT_CANDLE, LIT_TALLOW_CANDLE, LIT_TORCH, Meat, Metal, Need,
    Noodles, Piece, Point, RECIPES, Recipe, Sown, Stack, TALLOW_CANDLE, TORCH, Tool, Vessel, WOOL_CLOTHES, block,
    charcoal, chunk, hash, heading, item, latitude, meat, metal, noise, places, point, pots, ranks, torus, wood,
};

use crate::death::Hazard;
use crate::hash::HashSet;
use crate::jobs::Job;
use crate::places::{PlaceSet, Places};
use crate::populations::Populations;
use glam::{IVec3, Vec3};
use heat::Warm;
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// Simulation steps per second.
pub const TICK_RATE: f32 = 60.0;
pub const TICK: f32 = 1.0 / TICK_RATE;

/// How much of the way something gets in a tick to where it's going, if it's this quick to get there.
pub(crate) fn eases(quickness: f32) -> f32 {
    1.0 - (-quickness * TICK).exp()
}

/// The time of day the player starts.
pub const MORNING: f64 = 10.0 / 24.0 * DAY;
/// Of how many times that heat passes, there's one in which it's looked up whether an animal is in a room that nothing warmed
/// yet. That's every 5 seconds.
const ROOM_TURNS: u32 = 5 * TICK_RATE as u32 / Job::Heat.ticks();
/// The middle of the player's body, from their feet.
const BODY: glam::Vec3 = glam::Vec3::new(0.0, 0.9, 0.0);

/// A world, and all that moves in it. It's read as what's around those, so that's where `sim.world` is.
pub struct Sim {
    /// All that moves.
    pub entities: Entities,
    pub around: Setting,
}

/// All of a world but what moves in it. Whoever has their turn gets this and `Entities` apart from each other.
///
/// What's somewhere in the world, like fires and crates, has to come along with schematics, in `schematic.rs`.
pub struct Setting {
    pub world: World,
    /// Whether nobody's here, so that it's only the turn of who left last. No time may go by then.
    is_empty: bool,
    /// Whether time goes by even if the only one here is dead, as on a separate server.
    pub(crate) goes_on: bool,
    pub rules: Rules,
    /// Those who were here before, and may come back.
    pub(crate) away: Vec<Person>,
    /// Seconds since midnight before the first day.
    pub time: f64,
    pub heat: Heat,
    /// The same with nothing left out, while that's checked against it.
    pub(crate) full_heat: Option<Box<Heat>>,
    pub animals: Animals,
    /// What players call tame ones, by their `Life::id`.
    pub(crate) names: BTreeMap<u32, String>,
    /// What everyone is to be told in the chat: which tame animals died, and what players earned.
    pub(crate) to_say: Vec<String>,
    /// How many animals there are in all of the world, and where they can go.
    pub populations: Populations,
    /// Campfires that are burning, and for how many more seconds. Those that are down to coals have less than 0,
    /// and are out at `-COALS`.
    pub fires: Places<IVec3, f32>,
    /// How hot campfires are themselves. See `Sim::fire_temperature`.
    embers: Places<IVec3, fires::Ember>,
    /// Fires that bellows blew on.
    blown: Places<IVec3, Vec<bellows::Blow>>,
    /// Torches that have been put somewhere.
    pub torches: Places<IVec3, torches::Placed>,
    /// What was sown, and bushes that were planted.
    pub crops: Places<IVec3, Crop>,
    /// The eggs of raróg that lie somewhere, and for how many seconds each has been hot: see `rarogs`.
    pub rarog_eggs: Places<IVec3, f32>,
    /// What's in the crates and on the racks that aren't empty.
    pub crates: Places<IVec3, food::Stored>,
    /// How warm the water is in pots over fires, and in those that are still warm from one. In others, it's as warm as the air.
    pub pots: Places<IVec3, f32>,
    /// The chests that aren't empty.
    pub chests: Places<IVec3, Chest>,
    /// What's on the tables and shelves that aren't empty.
    pub tables: Places<IVec3, tables::Laid>,
    /// What's written on the signs that aren't empty.
    pub signs: Places<IVec3, String>,
    /// Nests of bees.
    pub hives: Vec<bees::Hive>,
    /// Where those have been looked for.
    searched: HashSet<ChunkPos>,
    /// What's too far from what holds it up.
    pub creaks: Vec<Creak>,
    /// Whether things fall if they aren't held up well enough.
    pub collapses: bool,
    /// Whether water flows.
    pub flows: bool,
    /// Weather to have instead of what there would be.
    pub forced_weather: Option<Forced>,
    /// What made a sound in the last tick.
    pub noises: Vec<Noise>,
    /// What made one in the tick before, after the animals had listened.
    late_noises: Vec<Noise>,
    /// What animals did to others in their turns. No animal hears it: it's only added to `noises` after all turns.
    fights: Vec<Noise>,
    /// How many of `noises` they've heard.
    heard: usize,
    /// How many of those can be public, for each player.
    pub most_public: u32,
    /// The public ones of others. Only a client has them here.
    pub theirs: Vec<Theirs>,
    /// All that there are here.
    pub advancements: Advancements,
    /// Where everyone was in the last ticks.
    past: hindsight::Hindsight,
    /// What the wind moves.
    moved: wind::Moved,
    /// See `drifted`.
    drifted: wind::Drifted,
    /// Axles and the wheels on them.
    pub shafts: Vec<turning::Shaft>,
    /// Steam engines, by the block that their axle is in.
    pub engines: Places<IVec3, engines::Engine>,
    ticks: u32,
}

impl Deref for Sim {
    type Target = Setting;

    #[inline]
    fn deref(&self) -> &Setting {
        &self.around
    }
}

impl DerefMut for Sim {
    #[inline]
    fn deref_mut(&mut self) -> &mut Setting {
        &mut self.around
    }
}

impl Sim {
    /// Wait until all land that was ever explored is on the map: for tools.
    pub fn finish_map(&mut self) {
        while !self.world.chunks.atlas.go_on() {
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
    }

    /// Wait until there's land as far as the players see, without time passing: for tools.
    pub fn finish_far_view(&mut self) {
        while !self.world.chunks.has_far() {
            self.stream();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    pub fn new(seed: u32, load_radius: i32) -> Self {
        Self::on_land(Arc::new(Land::new(seed)), load_radius)
    }

    pub(crate) fn on_land(land: Arc<Land>, load_radius: i32) -> Self {
        let mut sim = Self::unvisited(land, load_radius);
        sim.prepare_here();
        sim
    }

    /// Load where the player is right now: for tools and tests, and whoever starts again after dying. Others wait for it.
    pub(crate) fn prepare_here(&mut self) {
        let p = self.entities.me.player.pos.floor().as_ivec3();
        self.world.prepare(p.x, p.z);
        self.stand_here();
    }

    /// A new one to be played in, with its weather kept: that comes first, as chunks have their snow from it.
    pub(crate) fn to_play(seed: u32, load_radius: i32) -> Self {
        let mut sim = Self::unvisited(Arc::new(Land::new(seed)), load_radius);
        sim.keep_weather();
        sim.arrive();
        sim
    }

    /// Nothing is loaded yet, not even where the player is.
    fn unvisited(land: Arc<Land>, load_radius: i32) -> Self {
        let world = World::on_land(land, load_radius);
        let player = Player::at(world.start_point());
        Self::empty(world, player)
    }

    fn empty(world: World, player: Player) -> Self {
        let animals = Animals::new(world.land.clone());
        let populations = Populations::new(world.land.clone());
        let me = Person { player, ..Person::new(UNNAMED, Vec3::ZERO) };
        let around = Setting {
            world,
            is_empty: false,
            goes_on: false,
            rules: Rules::default(),
            away: Vec::new(),
            time: MORNING,
            heat: Heat::default(),
            full_heat: None,
            animals,
            names: BTreeMap::new(),
            to_say: Vec::new(),
            populations,
            fires: Places::default(),
            embers: Places::default(),
            blown: Places::default(),
            torches: Places::default(),
            crops: Places::default(),
            rarog_eggs: Places::default(),
            crates: Places::default(),
            pots: Places::default(),
            chests: Places::default(),
            tables: Places::default(),
            signs: Places::default(),
            hives: Vec::new(),
            searched: HashSet::default(),
            creaks: Vec::new(),
            collapses: true,
            flows: true,
            forced_weather: None,
            noises: Vec::new(),
            late_noises: Vec::new(),
            fights: Vec::new(),
            heard: 0,
            most_public: MOST_PUBLIC,
            theirs: Vec::new(),
            advancements: Advancements::default(),
            past: hindsight::Hindsight::default(),
            moved: wind::Moved::default(),
            drifted: wind::Drifted::default(),
            shafts: Vec::new(),
            engines: Places::default(),
            ticks: 0,
        };
        Self { entities: Entities::only(me), around }
    }
}

impl Setting {
    /// The time of day, from 0 up to 24.
    pub fn hour(&self) -> f32 {
        climate::hour(self.time)
    }
}

impl Sim {
    /// Counted from the start of the world, from 1. To show it, see `climate::year_and_day`.
    pub fn day(&self) -> u32 {
        climate::day(self.time)
    }

    /// Advance by one `TICK`, in which the player does this.
    pub fn tick(&mut self, input: &Input) {
        self.entities.me.steps = vec![players::Step::here(*input)];
        self.pass();
    }

    /// Advance by one `TICK`, in which everyone does what's in their `steps`.
    pub(crate) fn pass(&mut self) {
        let mut lap = metrics::Lap::start();
        self.world.trim_log();
        self.late_noises = self.around.noises.split_off(self.around.heard.min(self.around.noises.len()));
        (self.noises, self.heard) = (Vec::new(), 0);
        self.each(Self::tick_chest);
        self.each(Self::add_up_input);
        if self.is_alone() && !self.is_up() && !self.goes_on && !self.entities.me.player.is_spectating() {
            self.hold_still();
            self.stream();
            return;
        }
        self.each(|sim| match sim.is_up() {
            true => sim.rest(),
            false if sim.entities.me.player.is_spectating() => {}
            false => sim.lie_still(),
        });
        self.let_doze();
        lap.end(&metrics::MOVING);
        let season = self.season();
        self.time += f64::from(TICK);
        self.world.time = self.time;
        self.world.keep_up_weather();
        self.drift_on(f64::from(TICK));
        // Before the players move, so that they're never left inside of it.
        let weather = self.weather();
        self.around.world.pass_weather(&weather, &self.around.heat);
        self.world.settle_snow();
        lap.end(&metrics::WEATHER);
        self.each_up(|sim| {
            sim.entities.me.falling =
                if sim.entities.me.player.on_ground { 0.0 } else { -sim.entities.me.player.velocity.y };
            sim.take_steps();
        });
        self.each(|sim| {
            if sim.entities.me.player.is_spectating() {
                sim.take_steps();
            }
        });
        self.each_up(Self::step_into_boat);
        self.tick_sleds();
        self.tick_boats();
        self.each(|sim| sim.entities.me.since_hurt += TICK);
        self.fall_through_ice();
        let loads = self.loads_that_strain();
        self.strain_rails(&loads);
        self.strain_ice(&loads);
        self.each_up(Self::land);
        self.each_up(Self::hear_steps);
        lap.end(&metrics::MOVING);
        self.stream();
        lap.end(&metrics::STREAMING);
        if self.flows {
            let centers = self.centers();
            self.around.world.tick_water(&centers, self.around.ticks);
        }
        lap.end(&metrics::WATER);
        self.drop_sticks();
        self.tick_trees();
        self.each(Self::do_steps);
        self.each(Self::tick_fishing);
        lap.end(&metrics::HANDS);
        self.tick_animals();
        lap.end(&metrics::ANIMALS);
        self.heard = self.noises.len();
        self.tick_bolts();
        self.tick_bees();
        self.tick_structures();
        self.tick_drops();
        self.tick_wind();
        self.tick_shafts();
        self.tick_engines();
        self.tick_driven();
        self.burn();
        self.tick_torches();
        lap.end(&metrics::THINGS);
        if self.is_due(Job::Heat) {
            self.pass_heat(Job::Heat.seconds());
        } else {
            self.go_on_with_heat();
        }
        lap.end(&metrics::HEAT);
        if self.is_due(Job::Crops) {
            self.tick_crops(Job::Crops.seconds());
            self.tick_rarog_eggs(Job::Crops.seconds());
        }
        if self.is_due(Job::Roofed) {
            self.tick_roofed();
        }
        lap.end(&metrics::CROPS);
        if self.is_due(Job::Spoiling) {
            self.spoil_food(Job::Spoiling.seconds());
        }
        lap.end(&metrics::SPOILING);
        // After all that changes blocks.
        self.drop_broken();
        self.lose_beds();
        self.tick_ladders();
        self.tick_signs();
        let wears = self.is_due(Job::WearClothes);
        self.ticks = self.ticks.wrapping_add(1);
        let spring = season == Season::Winter && self.season() == Season::Spring;
        self.each_up(|sim| {
            sim.live(wears);
            if sim.entities.me.death.is_none() && spring {
                sim.entities.me.winters += 1;
                sim.entities.me.won = true;
            }
            sim.wake();
        });
        // What they did in their last tick counts too.
        let earns = Job::Advancements.is_due(self.ticks);
        self.each_up(|sim| {
            sim.count_tick();
            if earns {
                sim.earn();
            }
        });
        self.each(Self::notice_move);
        self.bring_back();
        self.remember();
    }

    /// What the world does to the player. `wears` is whether clothes wear now, if they're of use.
    fn live(&mut self, wears: bool) {
        self.entities.me.here.in_water = self.entities.me.player.in_water(&self.world);
        if self.entities.me.here.in_water {
            self.entities.me.here.water = self.temperature(self.entities.me.player.waist());
        }
        self.entities.me.here.rained_on = if self.is_under_roof() { 0.0 } else { self.rain() };
        let dangers = Dangers {
            burning: self.entities.me.player.in_fire(&self.world),
            // Those in a bed or a boat are where that has them.
            smothered: self.walks() && self.entities.me.player.is_smothered(&self.world),
            smoke: self.world.chokes(self.entities.me.player.head()),
            // Nobody sleeps in a flooded bed, and `player` is still where they went to bed from.
            under_water: self.entities.me.sleep.is_none()
                && self.entities.me.player.is_head_under_water(&self.world)
                && !self.is_in_boat(),
        };
        // They last as long as they're of use.
        if wears && self.felt() < vitals::COMFORTABLE {
            let tore = self.entities.me.inventory.wear_clothes();
            if tore {
                self.around.make_noise(Sound::Tear, self.entities.me.player.pos + glam::Vec3::Y);
            }
        }
        if wears {
            self.wear_skis();
        }
        let exertion = match self.entities.me.doing.walk {
            glam::Vec2::ZERO => 0.0,
            _ if self.is_carried() => 0.0,
            _ => {
                load::effort(self.entities.me.player.load + self.entities.me.player.pull)
                    + if self.is_running() { 0.8 } else { 0.0 }
            }
        };
        let warming = self.warming();
        let Person { player, vitals, .. } = &mut *self.entities.me;
        for (hurts, by) in vitals.tick(&mut player.health, warming, dangers, exertion) {
            self.turn().hurt_me(by, hurts);
        }
    }

    /// Whether the player sits or stands in a boat.
    pub(crate) fn is_in_boat(&self) -> bool {
        let id = self.entities.me.id;
        self.entities.me.player.aboard || self.entities.boats.iter().any(|boat| boat.rowers.iter().any(|r| r.0 == id))
    }

    /// Whether the player sits in or on what goes without any work of theirs, like a train.
    fn is_carried(&self) -> bool {
        self.entities.me.player.rides.is_some()
            || self
                .entities
                .sleds
                .iter()
                .any(|sled| sled.rider == Some(self.entities.me.id) && !sled.kind.is_pushed_by_rider())
    }

    /// Whether the player does run, and not only hold the key: nobody swims, climbs or rides a cart any faster for that, and a
    /// moose does the running itself. They
    /// do paddle harder.
    fn is_running(&self) -> bool {
        self.entities.me.player.runs(&self.entities.me.doing)
            && !self.entities.me.here.in_water
            && !self.entities.me.player.hangs(&self.world)
            && self.entities.me.player.rides.is_none()
            && !self.entities.sleds.iter().any(|sled| sled.rider == Some(self.entities.me.id))
    }

    /// Have the player be as slow, and stay as high up on snow, as what they carry and wear makes them.
    pub(crate) fn notice_carried(&mut self) {
        self.entities.me.player.load = self.entities.me.inventory.load();
        self.entities.me.player.skis = self.entities.me.inventory.wears(Item::Skis);
        self.entities.me.player.picks = self.entities.me.inventory.climbing_picks().map(faces::speed);
        self.entities.me.player.guards = self.is_guarding();
    }

    /// All of a tick that a client does too, before it's told: move the player. Call it only if `walks`.
    pub(crate) fn walk(&mut self, input: &Input) {
        self.notice_carried();
        self.entities.me.player.tick(&self.around.world, input);
    }

    /// After getting through a winter: keep playing.
    pub fn carry_on(&mut self) {
        self.entities.me.won = false;
    }
}

impl Setting {
    pub fn season(&self) -> Season {
        climate::season(self.time)
    }

    pub fn weather(&self) -> Weather {
        self.world.weather_at(self.time).forced(self.forced_weather)
    }
}

impl Sim {
    /// How fast the player warms up, per second. Less than 0 is getting colder.
    pub fn warming(&self) -> f32 {
        let felt = self.felt();
        if self.entities.me.here.in_water {
            vitals::warming_in_water(felt)
        } else {
            vitals::warming(felt, self.entities.me.inventory.heat_lost())
        }
    }

    /// How hard it's storming where the player is, 0 to 1.
    pub fn storm(&self) -> f32 {
        self.weather().at(self.entities.me.player.pos).storm
    }

    /// How much worse than the mildest storms it is there, 0 to 1.
    pub fn severity(&self) -> f32 {
        self.weather().at(self.entities.me.player.pos).severity
    }

    /// What someone does who died, or looks at the end of the winter, while the world goes on without them.
    fn lie_still(&mut self) {
        self.do_steps();
        (self.entities.me.player.previous_pos, self.entities.me.player.turned) = (self.entities.me.player.pos, 0.0);
        self.entities.me.player.previous_rise = self.entities.me.player.rise;
        self.entities.me.hands.hold_still();
        self.entities.me.line.iter_mut().for_each(|line| line.hold_still());
    }

    /// For drawing while time stands still.
    pub fn hold_still(&mut self) {
        self.each(Self::lie_still);
        self.entities.hold_still();
        self.animals.flocks.iter_mut().for_each(|flock| flock.hold_still());
        self.moved.hold_still();
        self.shafts.iter_mut().for_each(turning::Shaft::hold_still);
    }

    /// How hard it's snowing where the player is, 0 to 1.
    pub fn snowfall(&self) -> f32 {
        self.weather().at(self.entities.me.player.pos).snowfall
    }

    /// How hard it's raining where the player is, 0 to 1, even if it doesn't reach them.
    pub fn rain(&self) -> f32 {
        self.weather().at(self.entities.me.player.pos).rain
    }

    /// Whether something over the player's head keeps rain off them. Trees do too.
    pub fn is_under_roof(&self) -> bool {
        self.is_covered(self.entities.me.player.head())
    }

    /// Whether something over a cell keeps rain out of it.
    fn is_covered(&self, p: IVec3) -> bool {
        self.world.is_covered(p)
    }

    /// Hurt the player if they just landed too hard.
    fn land(&mut self) {
        let damage = vitals::fall_damage(self.entities.me.player.fell);
        if damage > 0.0 {
            self.turn().hurt_me(Hazard::Fall, damage);
        }
        let damage = vitals::crash_damage(self.entities.me.player.crashed);
        if damage > 0.0 {
            self.turn().hurt_me(Hazard::Crash, damage);
        }
    }

    fn burn(&mut self) {
        self.settle_fires();
        let (world, blown) = (&mut self.around.world, &self.around.blown);
        self.around.fires.retain(|&p, fuel| {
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

    /// What gives off heat, or takes it.
    fn warm(&self) -> impl Iterator<Item = Warm> {
        let players = self.those_up().map(|p| {
            let (pos, heat) = (p.player.head(), heat::PLAYER_HEAT);
            Warm { pos, heat, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false }
        });
        let burrows: PlaceSet<IVec3> =
            self.animals.burrows.iter().filter(|b| !b.tunnel).flat_map(|b| b.way.iter().copied()).collect();
        let animals = self.entities.animals.iter().filter(|a| a.health > 0.0).map(move |a| {
            let pos = (a.pos + glam::Vec3::Y * a.size().1 / 2.0).floor().as_ivec3();
            let in_burrow = burrows.contains(&pos);
            let is_turn = a.id.wrapping_add(self.ticks / Job::Heat.ticks()).is_multiple_of(ROOM_TURNS);
            Warm {
                pos,
                heat: a.kind.heat() * a.life.size(a.kind),
                flame: None,
                smoke: 0.0,
                in_burrow,
                waits: !is_turn,
                moves: false,
            }
        });
        let colds = self.entities.animals.iter().flat_map(|a| a.breathes_cold(&self.world).chain(a.radiates_cold()));
        let fires = self.all_fires().map(Warm::from);
        players.chain(fires).chain(animals).chain(colds).filter(|w| w.heat != 0.0)
    }
}

impl Setting {
    /// How high the flames of a fire are, 0 to 1. Coals have none.
    pub fn flames(&self, fire: IVec3) -> f32 {
        self.fires.get(&fire).map_or(0.0, |fuel| (fuel / FADES).clamp(0.0, 1.0))
    }
}

impl Sim {
    /// Have the player be as well as anyone can be.
    pub fn heal(&mut self) {
        self.entities.me.vitals = Vitals::default();
        self.entities.me.player.health = vitals::MOST;
    }

    /// After dying: start again in the same world, at the same time, by the bed if there is one.
    pub fn respawn(&mut self) {
        self.turn().take_in_line();
        // In older saves, the dead still have their things.
        self.turn().drop_inventory();
        if let Some(pos) = self.by_bed() {
            self.entities.me.player = Player::at(pos);
        } else {
            self.entities.me.player = Player::at(self.world.start_point());
            self.prepare_here();
        }
        self.entities.me.vitals = Vitals::default();
        self.entities.me.since_hurt = f32::MAX;
        // As much time passed here as before.
        let limits = std::mem::take(&mut self.entities.me.hands.limits);
        self.entities.me.hands = Hands::default();
        self.entities.me.hands.limits = limits;
        self.turn().let_go();
        self.turn().give_up_seat();
        (self.entities.me.death, self.entities.me.killer, self.entities.me.died_at, self.entities.me.out_for) =
            (None, None, None, 0);
        // They were put there, and didn't go.
        self.entities.me.treks = Default::default();
        self.entities.me.sleep = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_those_whom_it_makes_faster_run() {
        let mut sim = made::sim(1, 1);
        sim.entities.me.player.on_ground = true;
        sim.entities.me.doing = Input { walk: glam::Vec2::Y, run: true, ..Input::default() };
        assert!(sim.is_running());
        sim.entities.me.here.in_water = true;
        assert!(!sim.is_running());
        sim.entities.me.here.in_water = false;
        let mut cart = Sled::at(sim.entities.me.player.pos, 0.0);
        cart.rider = Some(sim.entities.me.id);
        sim.entities.sleds.push(cart);
        assert!(!sim.is_running());
    }

    #[test]
    fn trains_carry_who_is_in_them_but_carts_are_pushed_along() {
        use sleds::SledKind::{Cart, EngineCar, TrainCar};
        let mut sim = made::sim(1, 1);
        assert!(!sim.is_carried());
        sim.entities.sleds.push(Sled { rider: Some(sim.entities.me.id), ..Sled::at(sim.entities.me.player.pos, 0.0) });
        let carried = [Cart, EngineCar, TrainCar].map(|kind| {
            sim.entities.sleds[0].kind = kind;
            sim.is_carried()
        });
        assert_eq!(carried, [false, true, true]);
    }
}
