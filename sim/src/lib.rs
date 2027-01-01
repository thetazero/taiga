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
mod digging;
mod doze;
pub mod dragons;
pub mod driving;
mod drops;
mod eating;
pub mod ecology;
pub mod engines;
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
pub use players::{Crowd, Person, PlayerId, Someone, UNNAMED, Whereabouts};
pub use rules::Rules;
pub use saplings::Stage;
pub use save::{Save, Schematic, Snapshot};
pub use sleds::Sled;
pub use sleep::{Sleep, sleep_eye};
pub use sound::{Material, Noise, Sound};
pub use stats::{Stat, Stats};
pub use store::Store;
pub use stress::{Creak, FallingBlock};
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
pub use taiga_entities::{Entity, is_entity};
pub(crate) use taiga_entities::{body, falling};

// What things are, with no world around them.
#[cfg(debug_assertions)]
pub(crate) use taiga_matter::by_seed;
pub use taiga_matter::food::CHEST_HOLDS;
pub use taiga_matter::{
    Berry, Block, Bush, CANDLE, CLOTHES, COALS, Chunk, ChunkPos, Cure, DAY, EggOf, FADES, FLAT_SIDES, FUR_CLOTHES,
    Flat, Group, Item, Keeps, LINEN_CLOTHES, LIT_CANDLE, LIT_TALLOW_CANDLE, LIT_TORCH, Meat, Metal, Need, Noodles,
    Piece, Point, RECIPES, Recipe, Sown, TALLOW_CANDLE, TORCH, Tool, Vessel, WOOL_CLOTHES, block, charcoal, chunk,
    hash, heading, item, latitude, meat, metal, noise, places, point, pots, ranks, torus, wood,
};

use crate::damage::Damage;
use crate::hash::HashSet;
use crate::jobs::Job;
use crate::places::{PlaceSet, Places};
use crate::populations::Populations;
use glam::{IVec2, IVec3};
use heat::Warm;
use std::collections::{BTreeMap, BTreeSet};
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

/// What's somewhere in the world, like fires and crates, has to come along with schematics, in `schematic.rs`.
pub struct Sim {
    pub world: World,
    /// Whose turn it is. What's their own is here: see `players`.
    pub id: PlayerId,
    pub character: Character,
    /// Whether they're an op of the server.
    pub is_op: bool,
    /// Whether nobody's here, so that it's only the turn of who left last. No time may go by then.
    is_empty: bool,
    /// Whether time goes by even if the only one here is dead, as on a separate server.
    pub(crate) goes_on: bool,
    pub rules: Rules,
    /// Everyone else who's here.
    pub(crate) others: Vec<Person>,
    /// Those who were here before, and may come back.
    pub(crate) away: Vec<Person>,
    pub player: Player,
    /// Seconds since midnight before the first day.
    pub time: f64,
    pub vitals: Vitals,
    /// Seconds since the player was last hurt by anything but cold and hunger.
    pub since_hurt: f32,
    /// What they die of if that was too much.
    pub(crate) hurt_by: &'static str,
    /// What the other player is called who hurt them then, if one did.
    pub(crate) killer: Option<String>,
    pub inventory: Inventory,
    pub heat: Heat,
    /// The same with nothing left out, while that's checked against it.
    pub(crate) full_heat: Option<Box<Heat>>,
    pub hands: Hands,
    pub animals: Animals,
    /// What players call tame ones, by their `Life::id`.
    pub(crate) names: BTreeMap<u32, String>,
    /// What everyone is to be told in the chat: which tame animals died, and what players earned.
    pub(crate) to_say: Vec<String>,
    /// How many animals there are in all of the world, and where they can go.
    pub populations: Populations,
    /// Ice that dragons threw, while it flies.
    pub bolts: Vec<dragons::Bolt>,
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
    /// The one that the player has open. It's closed if they can't reach it anymore.
    pub open_chest: Option<OpenChest>,
    pub sleds: Vec<Sled>,
    /// Nests of bees.
    pub hives: Vec<bees::Hive>,
    /// Where those have been looked for.
    searched: HashSet<ChunkPos>,
    /// The line of the fishing rod, while it's cast.
    pub line: Option<Line>,
    pub boats: Vec<Boat>,
    /// Items lying in the world.
    pub drops: Vec<Drop>,
    /// Blocks that nothing held up anymore, until they land.
    pub falling_blocks: Vec<FallingBlock>,
    /// What's too far from what holds it up.
    pub creaks: Vec<Creak>,
    /// Whether things fall if they aren't held up well enough.
    pub collapses: bool,
    /// Whether water flows.
    pub flows: bool,
    /// Weather to have instead of what there would be.
    pub forced_weather: Option<Forced>,
    /// How many winters the player got through.
    pub winters: u32,
    /// Whether they only just did. They do nothing until they `carry_on`, and if they're alone, time stands still.
    pub won: bool,
    /// What the player died of, if they're dead.
    pub death: Option<&'static str>,
    /// When that was, in real seconds since 1970.
    pub(crate) died_at: Option<f64>,
    /// How many more real seconds they can't start again for, as of when that was last looked at.
    pub out_for: u32,
    /// What made a sound in the last tick.
    pub noises: Vec<Noise>,
    /// What made one in the tick before, after the animals had listened.
    late_noises: Vec<Noise>,
    /// How many of `noises` they've heard.
    heard: usize,
    /// How far the player has walked since their last step.
    stride: f32,
    /// Set while the player is asleep.
    pub sleep: Option<Sleep>,
    /// The head of the bed the player last placed or used.
    bed: Option<IVec3>,
    /// What the player marked on the map.
    pub waypoints: Vec<Waypoint>,
    /// How many of those can be public, for each player.
    pub most_public: u32,
    /// The public ones of others. Only a client has them here.
    pub theirs: Vec<Theirs>,
    /// Where the player died, along x and z.
    pub deaths: Vec<IVec2>,
    /// How often they did. They can take those off the map, but this stays.
    pub times_died: u32,
    /// What else they did in this world, all counted up.
    pub stats: Stats,
    /// How far they got along x and z since they last started from somewhere.
    pub(crate) treks: [stats::Trek; 2],
    /// What the advancements that they have are called.
    pub earned: BTreeSet<String>,
    /// All that there are here.
    pub advancements: Advancements,
    /// What the player did since the last tick, what they did in the last of those steps, and what that all comes to for
    /// this tick.
    steps: Vec<players::Step>,
    held: Input,
    doing: Input,
    /// Where everyone was in the last ticks.
    past: hindsight::Hindsight,
    /// Whether the player's client says what they place, dig and hit, so it's not for the server to find out.
    told_uses: bool,
    /// How fast they fell before this tick.
    falling: f32,
    /// How often they were moved by anything but their own steps.
    moves: u64,
    /// Where those took them, and how fast they were then.
    left_at: Option<(Point, glam::Vec3)>,
    /// Whether the player's client is still being told what's around them. Until it's done, nothing happens to them.
    arriving: bool,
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
        let p = self.player.pos.floor().as_ivec3();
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
        // What's a player's own is as for anyone who's new.
        let Person {
            id,
            character,
            is_op,
            vitals,
            since_hurt,
            hurt_by,
            killer,
            inventory,
            hands,
            open_chest,
            line,
            winters,
            won,
            death,
            died_at,
            out_for,
            stride,
            sleep,
            bed,
            waypoints,
            deaths,
            times_died,
            stats,
            treks,
            earned,
            steps,
            told_uses,
            held,
            doing,
            falling,
            moves,
            left_at,
            arriving,
            player: _,
            here: _,
        } = Person::new(UNNAMED, player.pos);
        Self {
            world,
            id,
            character,
            is_op,
            is_empty: false,
            goes_on: false,
            rules: Rules::default(),
            others: Vec::new(),
            away: Vec::new(),
            player,
            time: MORNING,
            vitals,
            since_hurt,
            hurt_by,
            killer,
            inventory,
            heat: Heat::default(),
            full_heat: None,
            hands,
            animals,
            names: BTreeMap::new(),
            to_say: Vec::new(),
            populations,
            bolts: Vec::new(),
            fires: Places::default(),
            embers: Places::default(),
            blown: Places::default(),
            torches: Places::default(),
            crops: Places::default(),
            crates: Places::default(),
            pots: Places::default(),
            chests: Places::default(),
            tables: Places::default(),
            signs: Places::default(),
            open_chest,
            sleds: Vec::new(),
            hives: Vec::new(),
            searched: HashSet::default(),
            line,
            boats: Vec::new(),
            drops: Vec::new(),
            falling_blocks: Vec::new(),
            creaks: Vec::new(),
            collapses: true,
            flows: true,
            forced_weather: None,
            winters,
            won,
            death,
            died_at,
            out_for,
            noises: Vec::new(),
            late_noises: Vec::new(),
            heard: 0,
            stride,
            sleep,
            bed,
            waypoints,
            most_public: MOST_PUBLIC,
            theirs: Vec::new(),
            deaths,
            times_died,
            stats,
            treks,
            earned,
            advancements: Advancements::default(),
            steps,
            past: hindsight::Hindsight::default(),
            told_uses,
            held,
            doing,
            falling,
            moves,
            left_at,
            arriving,
            moved: wind::Moved::default(),
            drifted: wind::Drifted::default(),
            shafts: Vec::new(),
            engines: Places::default(),
            ticks: 0,
        }
    }

    /// The time of day, from 0 up to 24.
    pub fn hour(&self) -> f32 {
        climate::hour(self.time)
    }

    /// Counted from the start of the world, from 1. To show it, see `climate::year_and_day`.
    pub fn day(&self) -> u32 {
        climate::day(self.time)
    }

    /// Advance by one `TICK`, in which the player does this.
    pub fn tick(&mut self, input: &Input) {
        self.steps = vec![players::Step::here(*input)];
        self.pass();
    }

    /// Advance by one `TICK`, in which everyone does what's in their `steps`.
    pub(crate) fn pass(&mut self) {
        let mut lap = metrics::Lap::start();
        self.world.trim_log();
        self.late_noises = self.noises.split_off(self.heard.min(self.noises.len()));
        (self.noises, self.heard) = (Vec::new(), 0);
        self.each(Self::tick_chest);
        self.each(Self::add_up_input);
        if self.is_alone() && !self.is_up() && !self.goes_on && !self.player.is_spectating() {
            self.hold_still();
            self.stream();
            return;
        }
        self.each(|sim| match sim.is_up() {
            true => sim.rest(),
            false if sim.player.is_spectating() => {}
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
        self.world.pass_weather(&weather, &self.heat);
        self.world.settle_snow();
        lap.end(&metrics::WEATHER);
        self.each_up(|sim| {
            sim.falling = if sim.player.on_ground { 0.0 } else { -sim.player.velocity.y };
            sim.take_steps();
        });
        self.each(|sim| {
            if sim.player.is_spectating() {
                sim.take_steps();
            }
        });
        self.each_up(Self::step_into_boat);
        self.tick_sleds();
        self.tick_boats();
        self.each(|sim| sim.since_hurt += TICK);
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
            self.world.tick_water(&centers, self.ticks);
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
            if sim.death.is_none() && spring {
                sim.winters += 1;
                sim.won = true;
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
        self.heat.here.in_water = self.player.in_water(&self.world);
        if self.heat.here.in_water {
            self.heat.here.water = self.temperature(self.player.waist());
        }
        self.heat.here.rained_on = if self.is_under_roof() { 0.0 } else { self.rain() };
        let smoke = self.world.chokes(self.player.head());
        let burning = self.player.in_fire(&self.world);
        // Those in a bed or a boat are where that has them.
        let smothered = self.walks() && self.player.is_smothered(&self.world);
        // They last as long as they're of use.
        if wears && self.felt() < vitals::COMFORTABLE {
            let tore = self.inventory.wear_clothes();
            if tore {
                self.make_noise(Sound::Tear, self.player.pos + glam::Vec3::Y);
            }
        }
        if wears {
            self.wear_skis();
        }
        let exertion = match self.doing.walk {
            glam::Vec2::ZERO => 0.0,
            _ if self.is_carried() => 0.0,
            _ => load::effort(self.player.load + self.player.pull) + if self.is_running() { 0.8 } else { 0.0 },
        };
        if !self.player.is_dead() {
            let warming = self.warming();
            for (hurts, by) in self.vitals.tick(&mut self.player.health, warming, burning, smoke, smothered, exertion) {
                self.damage_player(Damage::Pure, hurts, by);
            }
        }
        self.death = self.player.is_dead().then_some(self.hurt_by);
        if self.death.is_some() {
            let p = self.player.pos.floor().as_ivec3();
            self.deaths.push(IVec2::new(p.x, p.z));
            self.times_died += 1;
            self.died_at = Some(hardcore::now());
            // Others go on without them, and may want their seat, or what they pulled.
            self.take_in_line();
            self.let_go();
            self.give_up_seat();
            self.player.aboard = false;
            self.drop_inventory();
        }
    }

    /// Whether the player sits in or on what goes without any work of theirs, like a train.
    fn is_carried(&self) -> bool {
        self.player.rides.is_some()
            || self.sleds.iter().any(|sled| sled.rider == Some(self.id) && !sled.kind.is_pushed_by_rider())
    }

    /// Whether the player does run, and not only hold the key: nobody swims, climbs or rides a cart any faster for that, and a
    /// moose does the running itself. They
    /// do paddle harder.
    fn is_running(&self) -> bool {
        self.player.runs(&self.doing)
            && !self.heat.here.in_water
            && !self.player.hangs(&self.world)
            && self.player.rides.is_none()
            && !self.sleds.iter().any(|sled| sled.rider == Some(self.id))
    }

    /// Have the player be as slow, and stay as high up on snow, as what they carry and wear makes them.
    pub(crate) fn notice_carried(&mut self) {
        self.player.load = self.inventory.load();
        self.player.skis = self.inventory.wears(Item::Skis);
        self.player.picks = self.inventory.climbing_picks().map(faces::speed);
        self.player.guards = self.is_guarding();
    }

    /// All of a tick that a client does too, before it's told: move the player. Call it only if `walks`.
    pub(crate) fn walk(&mut self, input: &Input) {
        self.notice_carried();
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
        self.world.weather_at(self.time).forced(self.forced_weather)
    }

    /// How fast the player warms up, per second. Less than 0 is getting colder.
    pub fn warming(&self) -> f32 {
        let felt = self.felt();
        if self.heat.here.in_water {
            vitals::warming_in_water(felt)
        } else {
            vitals::warming(felt, self.inventory.heat_lost())
        }
    }

    /// How hard it's storming where the player is, 0 to 1.
    pub fn storm(&self) -> f32 {
        self.weather().at(self.player.pos).storm
    }

    /// How much worse than the mildest storms it is there, 0 to 1.
    pub fn severity(&self) -> f32 {
        self.weather().at(self.player.pos).severity
    }

    /// What someone does who died, or looks at the end of the winter, while the world goes on without them.
    fn lie_still(&mut self) {
        self.do_steps();
        (self.player.previous_pos, self.player.turned) = (self.player.pos, 0.0);
        self.player.previous_rise = self.player.rise;
        self.hands.hold_still();
        self.line.iter_mut().for_each(|line| line.hold_still());
    }

    /// For drawing while time stands still.
    pub fn hold_still(&mut self) {
        self.each(Self::lie_still);
        self.animals.hold_still();
        self.bolts.iter_mut().for_each(|bolt| bolt.hold_still());
        self.sleds.iter_mut().for_each(Sled::hold_still);
        self.boats.iter_mut().for_each(Boat::hold_still);
        self.drops.iter_mut().for_each(|drop| drop.hold_still());
        self.falling_blocks.iter_mut().for_each(|falling| falling.hold_still());
        self.moved.hold_still();
        self.shafts.iter_mut().for_each(turning::Shaft::hold_still);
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
        self.is_covered(self.player.head())
    }

    /// Whether something over a cell keeps rain out of it.
    fn is_covered(&self, p: IVec3) -> bool {
        self.world.is_covered(p)
    }

    /// Hurt the player if they just landed too hard.
    fn land(&mut self) {
        let damage = vitals::fall_damage(self.player.fell);
        if damage > 0.0 {
            self.damage_player(Damage::Pure, damage, vitals::FELL);
        }
        let damage = vitals::crash_damage(self.player.crashed);
        if damage > 0.0 {
            self.damage_player(Damage::Physical, damage, vitals::CRASHED);
        }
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

    /// What gives off heat, or takes it.
    fn warm(&self) -> impl Iterator<Item = Warm> {
        let players = self.those_up().map(|p| {
            let (pos, heat) = (p.player.head(), heat::PLAYER_HEAT);
            Warm { pos, heat, flame: None, smoke: 0.0, in_burrow: false, waits: false }
        });
        let burrows: PlaceSet<IVec3> =
            self.animals.burrows.iter().filter(|b| !b.tunnel).flat_map(|b| b.way.iter().copied()).collect();
        let animals = self.animals.all.iter().filter(|a| a.health > 0.0).map(move |a| {
            let pos = (a.pos + glam::Vec3::Y * a.size().1 / 2.0).floor().as_ivec3();
            let in_burrow = burrows.contains(&pos);
            let is_turn = a.tag.wrapping_add(self.ticks / Job::Heat.ticks()).is_multiple_of(ROOM_TURNS);
            Warm { pos, heat: a.kind.heat() * a.life.size(a.kind), flame: None, smoke: 0.0, in_burrow, waits: !is_turn }
        });
        let colds = self.animals.all.iter().flat_map(|a| a.breathes_cold(&self.world).chain(a.radiates_cold()));
        let fires = self.all_fires().map(Warm::from);
        players.chain(fires).chain(animals).chain(colds).filter(|w| w.heat != 0.0)
    }

    /// How high the flames of a fire are, 0 to 1. Coals have none.
    pub fn flames(&self, fire: IVec3) -> f32 {
        self.fires.get(&fire).map_or(0.0, |fuel| (fuel / FADES).clamp(0.0, 1.0))
    }

    /// Have the player be as well as anyone can be.
    pub fn heal(&mut self) {
        self.vitals = Vitals::default();
        self.player.health = vitals::MOST;
    }

    /// After dying: start again in the same world, at the same time, by the bed if there is one.
    pub fn respawn(&mut self) {
        self.take_in_line();
        // In older saves, the dead still have their things.
        self.drop_inventory();
        if let Some(pos) = self.by_bed() {
            self.player = Player::at(pos);
        } else {
            self.player = Player::at(self.world.start_point());
            self.prepare_here();
        }
        self.vitals = Vitals::default();
        self.since_hurt = f32::MAX;
        // As much time passed here as before.
        let limits = std::mem::take(&mut self.hands.limits);
        self.hands = Hands::default();
        self.hands.limits = limits;
        self.let_go();
        self.give_up_seat();
        (self.death, self.killer, self.died_at, self.out_for) = (None, None, None, 0);
        // They were put there, and didn't go.
        self.treks = Default::default();
        self.sleep = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_those_whom_it_makes_faster_run() {
        let mut sim = made::sim(1, 1);
        sim.player.on_ground = true;
        sim.doing = Input { walk: glam::Vec2::Y, run: true, ..Input::default() };
        assert!(sim.is_running());
        sim.heat.here.in_water = true;
        assert!(!sim.is_running());
        sim.heat.here.in_water = false;
        let mut cart = Sled::at(sim.player.pos, 0.0);
        cart.rider = Some(sim.id);
        sim.sleds.push(cart);
        assert!(!sim.is_running());
    }

    #[test]
    fn trains_carry_who_is_in_them_but_carts_are_pushed_along() {
        use sleds::SledKind::{Cart, EngineCar, TrainCar};
        let mut sim = made::sim(1, 1);
        assert!(!sim.is_carried());
        sim.sleds.push(Sled { rider: Some(sim.id), ..Sled::at(sim.player.pos, 0.0) });
        let carried = [Cart, EngineCar, TrainCar].map(|kind| {
            sim.sleds[0].kind = kind;
            sim.is_carried()
        });
        assert_eq!(carried, [false, true, true]);
    }
}
