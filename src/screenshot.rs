//! Draws one frame to a file, without a window.

use crate::SEED;
use crate::book::{Book, Topic};
use crate::chat::Chat;
use crate::cold::{Cold, Glow};
use crate::command::Command;
use crate::debug::Debug;
use crate::globe::Orbit;
use crate::graphics::{Graphics, Missed};
use crate::hud::{self, Naming, Open, Screen};
use crate::map::Map;
use crate::menu::{Menu, Page};
use crate::perspective::Perspective;
use crate::render::{Renderer, open_gpu};
use crate::scout;
use crate::servers::Server;
use crate::settings::{Setting, Settings};
use crate::sight::Sight;
use crate::signs::Writing;
use crate::staging::{self, Moored, full_crate};
use crate::stress::Stress;
use crate::thermal::Thermal;
use std::time::{Duration, Instant, SystemTime};
use taiga_sim::LOAD_RADIUS;
use taiga_sim::animals::Kind;
use taiga_sim::character::Feature;
use taiga_sim::chat::Said;
use taiga_sim::client::Seen;
use taiga_sim::dragons::{Attack, Strike};
use taiga_sim::food::Stored;
use taiga_sim::kills::{Grip, Kill};
use taiga_sim::nests::{Egg, Nest};
use taiga_sim::news::Teller;
use taiga_sim::ops::Names;
use taiga_sim::overview::Progress;
use taiga_sim::player::EYE_HEIGHT;
use taiga_sim::skeletons::TALL;
use taiga_sim::sleds::{Loaded, Puller, SledKind};
use taiga_sim::spiders;
use taiga_sim::tables::TABLE_SLOTS;
use taiga_sim::torches::Placed;
use taiga_sim::torus::off;
use taiga_sim::trains::{ENGINE, Link, Motor};
use taiga_sim::worlds::Saved;
use taiga_sim::young::Life;
use taiga_sim::{
    Action, Animal, Block, Character, DAY, Group, Input, Item, Origin, Player, PlayerId, Sign, Sim, Sled, Stack, Stage,
    TICK, Waypoint,
};
use taiga_sim::{NOT_LISTED, Nearby};

/// In pixels.
const SIZE: (u32, u32) = (1600, 900);
/// For how many seconds other players do what they do, one after another, if nothing else is said.
const FRIENDS_DO: f32 = 0.2;
/// How many frames are drawn in a tick, with `--frames`.
const FRAMES_PER_TICK: u32 = 3;
/// What the player rides gallops if they're to go faster than this, in blocks per second.
const GALLOPS: f32 = 7.0;
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Default)]
pub struct Options {
    file: String,
    at: Option<(f32, f32)>,
    origin: Option<Origin>,
    /// How far above the ground to look from, in blocks.
    up: Option<f32>,
    /// Degrees.
    look: (f32, f32),
    /// Where the eyes are, exactly. It can be inside of a house, or in the air.
    eye: Option<glam::Vec3>,
    /// The game to load.
    save: Option<String>,
    hour: Option<f32>,
    /// Seconds to let pass first.
    wait: Option<f32>,
    /// Whether things only fall while waiting, and not while everything loads.
    still: bool,
    /// Seconds of fuel that fires have left, as in `Sim::fires`.
    fuel: Option<f32>,
    /// Seconds that the bellows that are looked at have been pumped.
    pump: Option<f32>,
    /// Blocks to put somewhere after that, as in `put`, and how many seconds to wait again.
    pumped_put: Vec<(taiga_sim::Block, glam::IVec3, glam::IVec3)>,
    pumped_wait: f32,
    /// Layers of snow on the ground.
    snow: Option<f32>,
    /// Hours that grass has been growing.
    grass: Option<f64>,
    /// How far along digging what's looked at is, 0 to 1.
    dig: Option<f32>,
    /// Seconds that the player walks ahead at the end, as up a ladder, or up a face with climbing picks.
    walk: Option<f32>,
    /// Seconds that the player has been eating what's in hand.
    eat: Option<f32>,
    /// Seconds that the button has been held, to throw a spear or draw a bow.
    aim: Option<f32>,
    /// How many seconds ago that was let go of.
    throw: Option<f32>,
    /// How many seconds ago a fishing rod was cast.
    cast: Option<f32>,
    /// Degrees to turn by after that, to see it from the side, with `--at` and `--eye`.
    turn: Option<(f32, f32)>,
    /// Where all trees within so many blocks are felled, before it's `hour`.
    clear: Option<[i32; 3]>,
    /// Trees to grow before then: from which saplings, where, to which stage, and how high, or 0 for as high as it is then.
    grow: Vec<(Block, i32, i32, Stage, i32)>,
    /// How warm the player is, 0 to 100. With `--frames`, they stay that warm, and it shows.
    warmth: Option<f32>,
    /// For how many more seconds a shield can't be raised, as it took a hit.
    shield_rests: f32,
    /// For how many seconds the player hasn't breathed.
    without_air: f32,
    /// How long the player has slept in the bed they look at, in seconds.
    asleep: Option<f32>,
    /// What the player has, starting with what they hold.
    carry: Vec<Item>,
    /// What's on the fishing rod they hold, and how much.
    bait: Option<(Item, u32)>,
    /// What's in the off-hand.
    off_hand: Option<Item>,
    /// What the player wears.
    wear: Vec<Item>,
    /// How many seconds ago the player was hurt, and how healthy that left them, 0 to 100.
    hurt: Option<(f32, f32)>,
    /// For how many more seconds the player is out, who died in a hardcore world.
    out_for: Option<u32>,
    settings: Settings,
    hud: Option<Screen>,
    /// What was said just before.
    said: Vec<Said>,
    sight: Sight,
    perspective: Perspective,
    debug: Debug,
    /// As if this card were used, and not a faster one.
    graphics: Option<Graphics>,
    lists_players: bool,
    /// Blocks to put somewhere first, by name, and to fill up to another corner. Fires burn, and beehives have bees. Engines burn and face z. Water gets to flow while waiting.
    put: Vec<(taiga_sim::Block, glam::IVec3, glam::IVec3)>,
    /// What to put in crates, racks, casts and pots after that, or on tables and shelves, where each goes in the next slot: how many of what, and where those are. Charcoal may go
    /// where there's ore.
    store: Vec<(Item, u32, glam::IVec3)>,
    /// The same as `put`, after waiting, and then how many seconds to wait again.
    then_put: Vec<(taiga_sim::Block, glam::IVec3, glam::IVec3)>,
    then_wait: f32,
    /// After each of those, how many days to be far away for.
    away: Option<f64>,
    /// Of the picture, in pixels.
    size: Option<(u32, u32)>,
    /// How many times to draw it, to tell how long that takes.
    time: u32,
    /// How many more frames to draw, one after another at 60 per second, each to its own file, and how fast the player goes
    /// ahead meanwhile, in blocks per second. If they ride, that goes by itself. At 0, a friend who rides goes on instead.
    frames: Option<(f32, f32)>,
    /// How many ticks pass from each of those to the next, for a clip that's longer, with fewer frames per second.
    frame_ticks: Option<u32>,
    /// What the player does in `frames`, tick by tick, as they see it. Empty if it's only looked on.
    acts: Vec<Input>,
    /// Whether nobody notices who's looking, as when spectating.
    unnoticed: bool,
    /// The inventory's recipe book, and where the cursor is, in pixels.
    book: Book,
    cursor: (f32, f32),
    /// What's in the chest that's looked at, which is opened: items, and how many of each.
    chest: Option<Vec<(Item, u32)>>,
    /// The block in the middle of the map, if that isn't where the player is.
    map_at: Option<(f32, f32)>,
    /// The map is a torus, looked at from this far around it and over it, in degrees, and from this far away.
    map_torus: Option<[f32; 3]>,
    /// How many steps the map is zoomed out.
    zoom_out: u32,
    /// What's marked on it, and which of those is being edited.
    waypoints: Vec<Waypoint>,
    friends_waypoints: Vec<Waypoint>,
    public_waypoints: usize,
    edit_waypoint: Option<usize>,
    /// What they are, where, which way they look, in degrees, how healthy they are, 0 to 1, and how many seconds
    /// ago they were hit. Then how high, if it isn't on the ground.
    animals: Vec<(Kind, [f32; 5], Option<f32>)>,
    /// Other players: where, which way they look, in degrees, how high they stand if it isn't on top, what they're doing,
    /// and what they have on and hold.
    friends: Vec<([f32; 4], Option<f32>, Input, Vec<Item>)>,
    /// Who those are, in the same order, and after them, the player.
    characters: Vec<Character>,
    friends_do: Option<f32>,
    /// Where a sled is, which way its front is, in degrees, and how many crates of logs are on it. All of `animals`
    /// pull it, if there are any.
    sled: Option<[f32; 4]>,
    /// Whether that's a big one, and whether it has a seat, which the player sits on, or else the first of `friends`.
    sled_big: bool,
    sled_driven: Option<bool>,
    /// The same for carts, which go on rails that are there.
    carts: Vec<[f32; 4]>,
    /// Where an engine car on rails is, which way its front is, in degrees, and what's in the cars behind it: `c` for a
    /// full crate, `h` for a chest. One that starts with `x` is for an engine car without its engine.
    trains: Vec<([f32; 3], Vec<String>)>,
    /// Whether the player sits in the first of those without crates. The first friends sit in the others, or in all of them.
    carts_ridden: Option<bool>,
    /// How many days old those are that are called young, like `young deer`.
    animals_age: Option<f32>,
    young: Vec<bool>,
    /// How many years old dragons are.
    dragons_age: Option<f32>,
    /// How many days ago those that are near in their lairs laid an egg.
    dragons_laid: Option<f32>,
    /// What those attack with, how many seconds ago that started, and which way.
    animals_attack: Option<Attack>,
    /// Whether the last of `animals` is a dragon that comes to drive the one before it out of its nest, where that is.
    dragons_raid: bool,
    /// How they have a deer that they killed.
    dragons_kill: Option<Grip>,
    /// What spiders hold on to best: floors, ceilings, or walls to the west, east, north and south.
    spiders_on: usize,
    /// How well fed all of `animals` are, and one in a burrow, 0 to 1.
    animals_fed: Option<f32>,
    /// How much milk those have to give, 0 to 1. Then they're tame.
    animals_milk: Option<f32>,
    /// How much of their fleece is missing, 0 to 1. Then they're tame.
    animals_shorn: Option<f32>,
    /// Whether the player rides the first moose that's grown, and the first friends the others, or friends all of them. They're
    /// tame then, and saddled.
    animals_ridden: Option<bool>,
    /// How many hearts those have, with a part of one for what they had of the next, while they aren't tame.
    animals_hearts: Option<f32>,
    /// Whether grown moose are tame, and have a saddle on.
    animals_saddled: bool,
    /// Which of the friends owns those, from 1. Then they're tame.
    animals_owned: Option<u128>,
    /// What those are called, in order. Then they're tame.
    animals_named: Vec<String>,
    /// The log that those have in their mouths.
    animals_carry: Option<Block>,
    /// Whether those are asleep.
    animals_asleep: bool,
    /// Whether those are on whatever is highest there.
    animals_on_top: bool,
    /// How far skeletons among those have risen from their bones, 0 to 1, for each of them.
    skeletons_up: Vec<f32>,
    /// How far over the ground those are in the air, if they are.
    animals_up: Option<f32>,
    /// How fast those rise, if they're leaping out of the water.
    animals_leap: Option<f32>,
    /// Where a flock of geese is that flies south.
    flock: Option<glam::Vec3>,
    /// Look at the nest of this kind of bird, after waiting: the one with the most in it. The wild animals of the world are
    /// there then.
    nest: Option<Kind>,
    /// Look at the nearest bees' nest from so many blocks away, after waiting, and for how many seconds its bees are angry.
    hive: Option<(f32, f32)>,
    /// Boats on the water. The first friends sit in them.
    boats: Vec<Moored>,
    /// Friends with a rod cast it, and this many seconds pass.
    friends_cast: Option<f32>,
    /// Blocks to put somewhere once everything and everyone is in place, as in `put`, and how many seconds to wait then.
    last_put: Vec<(taiga_sim::Block, glam::IVec3, glam::IVec3)>,
    last_wait: Option<f32>,
    /// The hour to draw it at, with the snow and all that there was at `hour`.
    moment: Option<f64>,
    /// The weather to draw it in, whatever it would be then.
    weather: Option<taiga_sim::Forced>,
    /// Weather that someone conjured a while ago, as with `/weather`: it's only around the player.
    conjure: Option<String>,
    /// Instead of drawing anything, print how high the ground is between two corners.
    ground: Option<[i32; 4]>,
    /// Or save the world to a new file, with what was put there, after waiting.
    write: Option<String>,
    /// Draw a world from afar without the menu, from how far away.
    globe_far: Option<f32>,
    /// Dig a burrow for this kind near here, with one of them in it.
    burrow: Option<(Kind, (f32, f32))>,
}

/// So many numbers, with commas in between.
fn numbers<T: std::str::FromStr, const N: usize>(s: &str) -> Option<[T; N]> {
    s.split(',').map(|n| n.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()
}

/// Like `10,-20,house,Home`.
fn waypoint(text: &str) -> Option<Waypoint> {
    let [x, z, sign, name] = text.splitn(4, ',').collect::<Vec<_>>()[..] else { return None };
    let at = glam::IVec2::new(x.parse().ok()?, z.parse().ok()?);
    Some(Waypoint { sign: Sign::named(sign)?, name: name.into(), ..Waypoint::new(at) })
}

impl Options {
    /// Turn a way to see things on or off, as `value` says.
    fn see(&mut self, sight: Sight, value: &str) -> Option<()> {
        let is_on: bool = value.parse().ok()?;
        if is_on {
            self.sight = sight;
        }
        Some(())
    }

    pub fn parse(args: &[String]) -> Option<Self> {
        let pair = |s: &str| numbers::<f32, 2>(s).map(<(f32, f32)>::from);
        // Like `stone,1,2,3,4,5,6;air,7,8,9,7,8,9`, or `@` and the name of a file with that in it.
        let boxes = |s: &str| {
            let file = s.strip_prefix('@').map(std::fs::read_to_string).transpose().ok()?;
            file.as_deref()
                .unwrap_or(s)
                .trim()
                .split(';')
                .map(|part| {
                    let (block, rest) = part.split_once(',')?;
                    let [a, b, c, d, e, f] = numbers(rest)?;
                    let (from, to) = (glam::IVec3::new(a, b, c), glam::IVec3::new(d, e, f));
                    Some((taiga_sim::Block::named(block)?, from.min(to), from.max(to)))
                })
                .collect::<Option<Vec<_>>>()
        };
        let mut options = Self::default();
        for arg in args.chunks(2) {
            let [name, value] = arg else { return None };
            match name.as_str() {
                "--screenshot" => options.file = value.clone(),
                "--at" => options.at = Some(pair(value)?),
                "--seed" => options.origin = Some(value.parse().ok()?),
                "--up" => options.up = Some(value.parse().ok()?),
                "--look" => options.look = pair(value)?,
                "--save" => options.save = Some(value.clone()),
                "--eye" => options.eye = Some(numbers::<f32, 3>(value)?.into()),
                "--flock" => options.flock = Some(numbers::<f32, 3>(value)?.into()),
                "--hour" => options.hour = Some(value.parse().ok()?),
                "--wait" => options.wait = Some(value.parse().ok()?),
                "--still" => options.still = value.parse().ok()?,
                "--fuel" => options.fuel = Some(value.parse().ok()?),
                "--pump" => options.pump = Some(value.parse().ok()?),
                "--pumped-put" => options.pumped_put = boxes(value)?,
                "--pumped-wait" => options.pumped_wait = value.parse().ok()?,
                "--snow" => options.snow = Some(value.parse().ok()?),
                "--animals" => {
                    for animal in value.split(';') {
                        let (kind, rest) = animal.split_once(',')?;
                        let (x, rest) = rest.split_once(',')?;
                        let (x, height) = staging::with_height(x)?;
                        let rest = rest.split(',').map(|n| n.parse().ok());
                        let numbers: Vec<f32> = std::iter::once(Some(x)).chain(rest).collect::<Option<_>>()?;
                        let numbers = match numbers[..] {
                            [x, z, yaw] => [x, z, yaw, 1.0, 100.0],
                            [x, z, yaw, health, since_hit] => [x, z, yaw, health, since_hit],
                            _ => return None,
                        };
                        let young = kind.strip_prefix("young ");
                        let kind = young.unwrap_or(kind);
                        options.young.push(young.is_some());
                        options.animals.push((Kind::named(kind)?, numbers, height));
                    }
                }
                // Like `3,5,180,0,walk,fur coat,stone axe;4,5,0,-10,use,bow`.
                "--friends" => {
                    for friend in value.split(';') {
                        let parts: Vec<_> = friend.split(',').collect();
                        let [x, rest @ .., _] = parts.first_chunk::<5>()?;
                        let (x, height) = staging::with_height(x)?;
                        let rest = rest.iter().map(|n| n.parse().ok());
                        let numbers: Vec<f32> = std::iter::once(Some(x)).chain(rest).collect::<Option<_>>()?;
                        let input = match parts[4] {
                            "stand" => Input::default(),
                            "walk" => Input { walk: glam::Vec2::Y, ..Default::default() },
                            "jump" => Input { walk: glam::Vec2::Y, jump: true, ..Default::default() },
                            "crouch" => Input { crouch: true, ..Default::default() },
                            "creep" => Input { walk: glam::Vec2::Y, crouch: true, ..Default::default() },
                            "dig" => Input { dig: true, ..Default::default() },
                            "use" => Input { use_held: true, ..Default::default() },
                            "climb" => Input { walk: glam::Vec2::Y, use_held: true, ..Default::default() },
                            _ => return None,
                        };
                        let has = parts[5..].iter().copied().map(Item::named).collect::<Option<_>>()?;
                        options.friends.push((numbers.try_into().ok()?, height, input, has));
                    }
                }
                // Like `Ada,Light,Long,Red,None,Green,Brown;Olaf`: names, and what's chosen of `Feature::ALL`.
                "--characters" => {
                    for character in value.split(';') {
                        let mut parts = character.split(',');
                        let mut made = Character::default();
                        made.type_in(parts.next()?);
                        Feature::ALL.into_iter().zip(parts).for_each(|(feature, name)| made.pick(feature, name));
                        options.characters.push(made);
                    }
                }
                "--friends-do" => options.friends_do = Some(value.parse().ok()?),
                "--friends-cast" => options.friends_cast = Some(value.parse().ok()?),
                "--boats" => options.boats = value.split(';').map(Moored::parse).collect::<Option<_>>()?,
                "--last-put" => options.last_put = boxes(value)?,
                "--last-wait" => options.last_wait = Some(value.parse().ok()?),
                "--moment" => options.moment = Some(value.parse().ok()?),
                "--weather" => options.weather = Some(taiga_sim::Forced::named(value)?),
                "--conjure" => options.conjure = Some(value.clone()),
                "--write" => options.write = Some(value.clone()),
                "--globe-far" => options.globe_far = Some(value.parse().ok()?),
                "--ground" => options.ground = Some(numbers(value)?),
                "--sled" => options.sled = Some(numbers(value)?),
                "--sled-big" => options.sled_big = value == "true",
                "--sled-driven" => options.sled_driven = Some(by_player(value)?),
                // Like `3.5,-2.5,90,4;5.5,-2.5,90,0`.
                "--carts" => {
                    options.carts.extend(value.split(';').map(numbers).collect::<Option<Vec<_>>>()?);
                }
                // Like `3.5,-2.5,90,cccccccc,cchh`, where the last car has two chests.
                "--trains" => {
                    for train in value.split(';') {
                        let mut parts = train.split(',');
                        let mut number = || parts.next()?.parse().ok();
                        let at = [number()?, number()?, number()?];
                        options.trains.push((at, parts.map(String::from).collect()));
                    }
                }
                "--carts-ridden" => {
                    options.carts_ridden = Some(match value.as_str() {
                        "player" => true,
                        "friends" => false,
                        _ => return None,
                    });
                }
                "--animals-age" => options.animals_age = Some(value.parse().ok()?),
                "--dragons-age" => options.dragons_age = Some(value.parse().ok()?),
                // "held" or "eaten".
                "--dragons-raid" => options.dragons_raid = value.parse().ok()?,
                "--dragons-kill" => {
                    options.dragons_kill = Some(match value.as_str() {
                        "held" => Grip::Held,
                        "eaten" => Grip::Eaten,
                        _ => return None,
                    });
                }
                "--dragons-laid" => options.dragons_laid = Some(value.parse().ok()?),
                "--skeletons-up" => {
                    options.skeletons_up = value.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
                }
                "--spiders-on" => options.spiders_on = value.parse().ok()?,
                // Like `cold,1.5,0,-0.3,-1` for a dragon, `kick,0.15,0,0,1` for a moose, or
                // `pick,0.4,0,0,1` for a skeleton.
                "--animals-attack" => {
                    let (strike, rest) = value.split_once(',')?;
                    let numbers: Vec<f32> = rest.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
                    let [time, x, y, z] = numbers[..] else { return None };
                    let way = glam::Vec3::new(x, y, z).try_normalize()?;
                    options.animals_attack = Some(Attack { strike: Strike::named(strike)?, time, way });
                }
                "--animals-ridden" => {
                    options.animals_ridden = Some(by_player(value)?);
                }
                "--animals-saddled" => options.animals_saddled = value == "true",
                "--animals-milk" => options.animals_milk = Some(value.parse().ok()?),
                "--animals-shorn" => options.animals_shorn = Some(value.parse().ok()?),
                "--animals-owned" => options.animals_owned = Some(value.parse().ok()?),
                "--animals-named" => options.animals_named = value.split(',').map(Into::into).collect(),
                "--animals-hearts" => options.animals_hearts = Some(value.parse().ok()?),
                "--animals-fed" => options.animals_fed = Some(value.parse().ok()?),
                "--animals-carry" => options.animals_carry = Some(Block::named(value)?),
                "--animals-on-top" => options.animals_on_top = value.parse().ok()?,
                "--animals-up" => options.animals_up = Some(value.parse().ok()?),
                "--animals-leap" => options.animals_leap = Some(value.parse().ok()?),
                "--animals-asleep" => options.animals_asleep = value.parse().ok()?,
                "--nest" => options.nest = Some(Kind::named(value)?),
                "--hive" => options.hive = Some(pair(value)?),
                "--burrow" => {
                    let (kind, at) = value.split_once(',')?;
                    options.burrow = Some((Kind::named(kind)?, pair(at)?));
                }
                "--grass" => options.grass = Some(value.parse().ok()?),
                "--dig" => options.dig = Some(value.parse().ok()?),
                "--walk" => options.walk = Some(value.parse().ok()?),
                "--eat" => options.eat = Some(value.parse().ok()?),
                "--aim" => options.aim = Some(value.parse().ok()?),
                "--turn" => options.turn = Some(pair(value)?),
                "--throw" => options.throw = Some(value.parse().ok()?),
                "--cast" => options.cast = Some(value.parse().ok()?),
                "--clear" => options.clear = Some(numbers(value)?),
                "--grow" => {
                    for tree in value.split(';') {
                        let parts = tree.split(',').collect::<Vec<_>>();
                        let (&[sapling, x, z, stage], height) = parts.split_first_chunk()?;
                        let height = height.first().map_or(Some(0), |h| h.parse().ok())?;
                        let stage = [Stage::Sapling, Stage::Young, Stage::Full, Stage::Giant]
                            .get(stage.parse::<usize>().ok()?)?;
                        let sapling = Block::named(sapling).filter(|b| b.is_sapling())?;
                        options.grow.push((sapling, x.parse().ok()?, z.parse().ok()?, *stage, height));
                    }
                }
                "--warmth" => options.warmth = Some(value.parse().ok()?),
                "--shield-rests" => options.shield_rests = value.parse().ok()?,
                "--without-air" => options.without_air = value.parse().ok()?,
                "--asleep" => options.asleep = Some(value.parse().ok()?),
                "--carry" => options.carry = value.split(',').map(Item::named).collect::<Option<_>>()?,
                "--out-for" => options.out_for = Some(value.parse().ok()?),
                "--hurt" => options.hurt = Some(pair(value)?),
                "--wear" => options.wear = value.split(',').map(Item::named).collect::<Option<_>>()?,
                "--off-hand" => options.off_hand = Some(Item::named(value)?),
                "--size" => {
                    let (width, height) = pair(value)?;
                    // The rows of 4-byte pixels must be a multiple of 256 bytes.
                    options.size = Some((width as u32, height as u32)).filter(|s| s.0 % 64 == 0);
                    options.size?;
                }
                // Like `berries,5`.
                "--bait" => {
                    let (name, count) = value.split_once(',')?;
                    options.bait = Some((Item::named(name)?, count.parse().ok()?));
                }
                // Like `stick,20;hatchet,1`.
                "--chest" => {
                    let item = |part: &str| {
                        let (name, count) = part.split_once(',')?;
                        Some((Item::named(name)?, count.parse().ok()?))
                    };
                    options.chest = Some(value.split(';').map(item).collect::<Option<_>>()?);
                }
                "--group" => options.book.group = Group::ALL.into_iter().find(|g| g.name() == value)?,
                "--search" => options.book.search = value.clone(),
                "--how" => options.book.picture(Topic::named(value)?)?,
                "--only-makeable" => options.book.only_makeable = value.parse().ok()?,
                // Like `Iris Xe,RTX 3050`.
                "--missed-card" => {
                    let (used, faster) = value.split_once(',')?;
                    let missed = Missed { name: faster.into(), why: "It has no driver." };
                    options.graphics = Some(Graphics { card: used.into(), missed: Some(missed) });
                }
                // Like `text,hitboxes,chunks,ticks=60`. With `--time`, it knows how many frames there are in a second. There's
                // no server here to say how many ticks.
                "--debug" => {
                    for part in value.split(',') {
                        match part {
                            "text" => options.debug.text = true,
                            "hitboxes" => options.debug.hitboxes = true,
                            "chunks" => options.debug.chunks = true,
                            _ => options.debug.ticks = Some(part.strip_prefix("ticks=")?.parse().ok()?),
                        }
                    }
                }
                "--perspective" => {
                    options.perspective = match value.as_str() {
                        "behind" => Perspective::Behind,
                        "facing" => Perspective::Facing,
                        _ => return None,
                    }
                }
                "--stress" => options.see(Sight::Stress, value)?,
                "--flow" => options.see(Sight::Flow, value)?,
                "--put" => options.put = boxes(value)?,
                // Like `copper nugget,3,1,2,3;stick,1,4,5,6`.
                "--store" => {
                    let item = |part: &str| {
                        let [name, count, x, y, z] = part.split(',').collect::<Vec<_>>()[..] else { return None };
                        let at = glam::IVec3::new(x.parse().ok()?, y.parse().ok()?, z.parse().ok()?);
                        Some((Item::named(name)?, count.parse().ok()?, at))
                    };
                    options.store = value.split(';').map(item).collect::<Option<_>>()?;
                }
                "--then-put" => options.then_put = boxes(value)?,
                "--away" => options.away = Some(value.parse().ok()?),
                "--then-wait" => options.then_wait = value.parse().ok()?,
                "--thermal" => options.see(Sight::Thermal, value)?,
                "--map-at" => options.map_at = Some(pair(value)?),
                "--map-torus" => {
                    options.map_torus = Some(numbers(value)?);
                    options.settings.set(Setting::Torus, 1.0);
                }
                "--zoom-out" => options.zoom_out = value.parse().ok()?,
                // Like `10,-20,house,Home;30,40,fish,`.
                "--waypoints" => {
                    options.waypoints = value.split(';').map(waypoint).collect::<Option<_>>()?;
                }
                // The same, one of each friend in turn. Everyone sees them.
                "--friends-waypoints" => {
                    options.friends_waypoints = value.split(';').map(waypoint).collect::<Option<_>>()?;
                }
                // How many of the player's own everyone sees.
                "--public-waypoints" => options.public_waypoints = value.parse().ok()?,
                "--hide-waypoints" => match value.as_str() {
                    "yours" => options.settings.switch(Setting::YourWaypoints),
                    "others" => options.settings.switch(Setting::OthersWaypoints),
                    _ => return None,
                },
                "--edit-waypoint" => options.edit_waypoint = Some(value.parse().ok()?),
                "--cursor" => options.cursor = pair(value)?,
                "--view-distance" => options.settings.set(Setting::ViewDistance, value.parse().ok()?),
                "--time" => options.time = value.parse().ok()?,
                "--unnoticed" => options.unnoticed = value.parse().ok()?,
                "--frames" => options.frames = Some(pair(value)?),
                "--acts" => options.acts = acts(value)?,
                "--view-movement" => options.settings.set(Setting::ViewMovement, value.parse().ok()?),
                "--frame-ticks" => options.frame_ticks = Some(value.parse().ok()?),
                "--low-graphics" => {
                    options.settings.set(Setting::LowGraphics, f32::from(u8::from(value.parse::<bool>().ok()?)))
                }
                "--field-of-view" => options.settings.set(Setting::FieldOfView, value.parse().ok()?),
                "--hud" => {
                    options.hud = Some(match value.as_str() {
                        "play" => Screen::Playing,
                        // Who's on the server, as with Tab held.
                        "players" => {
                            options.lists_players = true;
                            Screen::Playing
                        }
                        "inventory" => Screen::Inventory(Open::default()),
                        "map" => Screen::Map(Map::new(glam::Vec3::ZERO, glam::Vec2::ZERO, Settings::default())),
                        "feats" => Screen::Feats(staging::some_feats(true)),
                        "only-stats" => Screen::Feats(staging::some_feats(false)),
                        "stats" => {
                            let mut page = staging::some_feats(true);
                            page.choose_stats();
                            Screen::Feats(page)
                        }
                        // Of what's looked at.
                        "naming" => Screen::Naming(Naming::default()),
                        // The sign that's looked at.
                        "writing" => Screen::Writing(Writing::default()),
                        // What was said shows, and in the first, more is typed.
                        "chat" | "said" => {
                            options.said = some_chat();
                            if value == "chat" { Screen::Chat("On my way".into()) } else { Screen::Playing }
                        }
                        "command" => Screen::Command(Command::of("/weather s", false, Names::default())),
                        // By an op, whom it can be about.
                        "ops" => Screen::Command(Command::of("/", true, Names::default())),
                        // By someone with cheats.
                        "spawn" => Screen::Command(Command::of("/spawn s", false, Names::default())),
                        "teleport" => {
                            let known = ["Aino", "Bo", "Mikko", "Mira", "Zoë"].map(String::from).into();
                            Screen::Command(Command::of("/tp Zoë ", true, Names { known, ..Names::default() }))
                        }
                        "pause" => Screen::Menu(Menu::new(Page::Paused, Settings::default())),
                        "menu" => Screen::Menu(Menu::new(Page::Main, Settings::default())),
                        "new" => Screen::Menu(Menu::new(Page::New, Settings::default())),
                        "hardcore" => {
                            let mut menu = Menu::new(Page::New, Settings::default());
                            menu.rules.hardcore = true;
                            Screen::Menu(menu)
                        }
                        "cheats" => {
                            let mut menu = Menu::new(Page::New, Settings::default());
                            menu.rules.cheats = true;
                            Screen::Menu(menu)
                        }
                        "named" => {
                            let mut menu = Menu::new(Page::New, Settings::default());
                            menu.type_in("Long winter");
                            Screen::Menu(menu)
                        }
                        "taken" => {
                            let mut menu = Menu::new(Page::New, Settings::default());
                            menu.type_in("Long winter");
                            menu.error = Some("There's already a world called Long winter".into());
                            Screen::Menu(menu)
                        }
                        "servers" | "unlisted" | "version" | "full" | "starting" => {
                            Screen::Menu(menu_with_servers(value))
                        }
                        "join" | "copied" => {
                            let mut menu = Menu::new(Page::Join, Settings::default());
                            if value == "copied" {
                                menu.copied = Some(taiga_sim::Key::from_secret([1; 32]).id());
                            }
                            menu.address = "example.org:25000".into();
                            Screen::Menu(menu)
                        }
                        "loading" => {
                            let mut menu = Menu::new(Page::Loading { here: true }, Settings::default());
                            menu.loaded = 40;
                            Screen::Menu(menu)
                        }
                        // With the server gone meanwhile, or not.
                        "opening" | "opens" | "returning" => {
                            let mut menu = Menu::new(Page::Opening, Settings::default());
                            let long = std::time::Duration::from_secs(3 * 3600 + 25 * 60 + 7);
                            let left = if value == "opens" { std::time::Duration::from_millis(2900) } else { long };
                            menu.crowd = taiga_sim::Waiting { names: vec!["Zoë".into(), "Max".into()], more: 3 };
                            menu.opens_in = left;
                            menu.is_returning = value == "returning";
                            Screen::Menu(menu)
                        }
                        // Kicked, who died in a hardcore world, and joining it again.
                        "kicked" => {
                            let mut menu = Menu::new(Page::Main, Settings::default());
                            menu.died = Some("You were crushed.".into());
                            menu.back = Some(std::time::Instant::now() + std::time::Duration::from_secs(9 * 60 + 49));
                            Screen::Menu(menu)
                        }
                        "out" => {
                            let mut menu = Menu::new(Page::Out, Settings::default());
                            menu.back = Some(std::time::Instant::now() + std::time::Duration::from_secs(9 * 60 + 49));
                            Screen::Menu(menu)
                        }
                        "password" | "wrong" => {
                            let mut menu = Menu::new(Page::Password, Settings::default());
                            menu.address = "example.org:25000".into();
                            if value == "password" {
                                menu.type_in("long winter");
                            } else {
                                menu.error = Some("Wrong password".into());
                            }
                            Screen::Menu(menu)
                        }
                        "open" => {
                            let mut menu = Menu::new(Page::Paused, Settings::default());
                            (menu.opened, menu.is_paused) = (Some("192.168.1.24".into()), false);
                            Screen::Menu(menu)
                        }
                        "release" => {
                            let mut menu = Menu::new(Page::Release, Settings::default());
                            menu.asked = Some(taiga_sim::worlds::Saved {
                                path: "World 1.taiga".into(),
                                name: "World 1".into(),
                                day: None,
                                changed: None,
                                release: Some("0.4.0".into()),
                            });
                            Screen::Menu(menu)
                        }
                        "called" => Screen::Menu(Menu::new(Page::Called { is_listed: true }, Settings::default())),
                        "crashed" => Screen::Menu(Menu::new(Page::Crashed, Settings::default())),
                        "character" => Screen::Menu(Menu::new(Page::Character { paused: false }, Settings::default())),
                        "controls" => Screen::Menu(Menu::new(Page::Controls { paused: false }, Settings::default())),
                        "settings" => Screen::Menu(Menu::new(Page::Settings { paused: false }, Settings::default())),
                        _ => return None,
                    });
                }
                _ => return None,
            }
        }
        if let Some(Screen::Inventory(open)) = &mut options.hud {
            open.book = std::mem::take(&mut options.book);
            open.cursor = options.cursor.into();
        }
        if let Some(Screen::Menu(menu)) = &mut options.hud {
            menu.settings = options.settings;
            if let Some(character) = options.characters.first() {
                menu.character = character.clone();
            }
        }
        (!options.file.is_empty()).then_some(options)
    }
}

pub fn put(sim: &mut Sim, boxes: &[(taiga_sim::Block, glam::IVec3, glam::IVec3)]) {
    for &(block, from, to) in boxes {
        for x in from.x..=to.x {
            for z in from.z..=to.z {
                for y in (from.y..=to.y).rev() {
                    let p = glam::IVec3::new(x, y, z);
                    sim.world.set(p, block);
                    if block.fire() > 0.0 {
                        sim.fires.insert(p, 300.0);
                    }
                    if let Some(size) = block.engine() {
                        let engine = taiga_sim::engines::Engine::new(glam::IVec3::Z, size.holds() * 0.7);
                        sim.put_engine(p, size, engine);
                    }
                    if let Some(combs) = block.combs().filter(|_| block.is_beehive()) {
                        // With bees in it.
                        let mut hive = taiga_sim::bees::Hive::built(p);
                        (hive.bees, hive.honey) = (true, f32::from(combs) + 0.5);
                        sim.hives.push(hive);
                    }
                    if let Some(torch) = block.torch().filter(|t| t.lit) {
                        sim.torches.insert(p, Placed { kind: torch.kind, left: 200.0, lit: true });
                    }
                }
            }
        }
    }
}

/// Whether it's the player who does it, rather than others.
fn by_player(who: &str) -> Option<bool> {
    match who {
        "player" => Some(true),
        "friends" => Some(false),
        _ => None,
    }
}

/// Put crates full of logs on a sled.
fn load(sled: &mut Sled, crates: usize) {
    for place in sled.crates.iter_mut().take(crates) {
        *place = Some(full_crate(Item::Block(Block::SpruceLog)));
    }
}

/// Put a train on rails that are there, and are straight.
fn put_train(sim: &mut Sim, [x, z, yaw]: [f32; 3], cars: &[String]) {
    let back = Sled::turn(yaw.to_radians()) * glam::Vec3::Z;
    let has_engine = cars.first().is_none_or(|first| !first.starts_with('x'));
    for i in 0..=cars.len() {
        let at = glam::Vec3::new(x, 0.0, z) + back * 4.0 * i as f32;
        let (cell_x, cell_z) = (at.x.floor() as i32, at.z.floor() as i32);
        let top = sim.world.prepare(cell_x, cell_z).y;
        let is_rails = |y: &i32| sim.world.block(cell_x, *y, cell_z).is_some_and(|b| b.rails().is_some());
        let y = (0..=top as i32).rev().find(is_rails).map_or(top, |y| y as f32);
        let mut car = Sled::at(at.with_y(y + 0.1), yaw.to_radians());
        car.kind = if i == 0 { SledKind::EngineCar } else { SledKind::TrainCar };
        car.links = [i > 0, i < cars.len()].map(|is| if is { Link::Coupled } else { Link::Open });
        car.motor = (i == 0 && has_engine).then(|| Motor::new(ENGINE.holds() * 0.7));
        let holds = if i == 0 { "" } else { cars[i - 1].trim_start_matches('x') };
        load(&mut car, holds.len());
        for (place, what) in car.crates.iter_mut().zip(holds.chars()) {
            match what {
                'c' => {}
                'h' => *place = Some(Loaded { chest: Some(Box::default()), ..Loaded::default() }),
                _ => *place = None,
            }
        }
        sim.entities.sleds.push(car);
    }
}

/// Let time pass, which doesn't harm the player.
pub fn pass(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds / TICK) as u32 {
        sim.heal();
        sim.tick(&Input::default());
    }
}

/// Let time pass with the player far away. Then they come back.
fn go_away(viewer: &mut Viewer, sim: &mut Sim, days: f64) {
    let settle = |sim: &mut Sim| {
        pass(sim, 1.0);
        while !sim.world.is_settled() {
            assert!(sim.entities.me.death.is_none(), "the player died");
            pass(sim, TICK);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let home = sim.entities.me.player.pos;
    let stand = |sim: &mut Sim, off: i32| {
        let (yaw, pitch) = (sim.entities.me.player.yaw, sim.entities.me.player.pitch);
        sim.entities.me.player = Player::at(sim.world.prepare(home.x.floor() as i32 + off, home.z.floor() as i32));
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (yaw, pitch);
    };
    pass(sim, 8.0);
    settle(sim);
    stand(sim, 2000);
    for _ in 0..3 {
        pass(sim, 8.0);
        settle(sim);
        sim.time += days * DAY / 3.0;
        know_weather(sim);
    }
    pass(sim, 12.0);
    settle(sim);
    // What's drawn is no longer seen, and is drawn anew.
    viewer.update(sim);
    stand(sim, 0);
    settle(sim);
}

/// Let each dragon that's near have laid an egg so many days ago.
fn lay_dragon_eggs(sim: &mut Sim, days: f32) {
    for (dragon, id) in sim.entities.animals.iter_mut().filter(|a| a.kind == Kind::IceDragon).zip(1 << 30..) {
        dragon.life.id = id;
        let mut nest = Nest::new(dragon.kind, id, dragon.pos.xz());
        nest.eggs.push(Egg::warmed(f64::from(days) * DAY));
        sim.around.animals.ecology.nests.push(nest);
    }
}

/// From where to look at a bird's nest, and which way.
fn view_of_nest(sim: &Sim, kind: Kind) -> Option<(glam::Vec3, glam::Vec3)> {
    let is_nest = |p: &glam::IVec3| sim.world.at(*p).is_some_and(Block::is_nest);
    let nests = sim.animals.ecology.nests.iter().filter(|n| n.kind == kind);
    let nests = nests.filter_map(|n| Some((n.place.filter(is_nest)?, n.eggs.len())));
    // Farther off, not everything is drawn.
    let near = nests.filter(|n| sim.entities.me.player.pos.distance(n.0.as_vec3()) < 100.0);
    let views = near.filter_map(|(p, eggs)| {
        let at = p.as_vec3() + glam::Vec3::new(0.5, 0.2, 0.5);
        let sees = |eye: &glam::Vec3| {
            let clear = |b: Block| b == Block::Air || b.is_nest();
            (0..=20).all(|i| sim.world.at(at.lerp(*eye, i as f32 / 20.0).floor().as_ivec3()).is_some_and(clear))
        };
        let ways = (0..16).map(|i| glam::Vec2::from_angle(i as f32 * std::f32::consts::TAU / 16.0));
        let eye = ways.map(|way| at + glam::Vec3::new(way.x * 1.5, 0.9, way.y * 1.5)).find(sees)?;
        let birds = sim.entities.animals.near(at.into(), 1.0).filter(|a| a.in_nest).count();
        Some(((birds, eggs), eye, (at - eye).normalize()))
    });
    views.max_by_key(|v| v.0).map(|v| (v.1, v.2))
}

/// Have the weather up to now be known, and all of the snow and ice that's seen from afar.
fn know_weather(sim: &mut Sim) {
    sim.keep_weather();
    sim.finish_cover();
}

/// What someone does, like `20;30:ahead+run+jump`: for how many ticks, and what's held down meanwhile.
fn acts(script: &str) -> Option<Vec<Input>> {
    let mut all = Vec::new();
    for part in script.split(';') {
        let (ticks, held) = part.split_once(':').unwrap_or((part, ""));
        let mut input = Input::default();
        for key in held.split('+').filter(|key| !key.is_empty()) {
            match key {
                "ahead" => input.walk.y = 1.0,
                "back" => input.walk.y = -1.0,
                "right" => input.walk.x = 1.0,
                "left" => input.walk.x = -1.0,
                "run" => input.run = true,
                "jump" => input.jump = true,
                "crouch" => input.crouch = true,
                "dig" => input.dig = true,
                "use" => input.use_held = true,
                _ => return None,
            }
        }
        all.extend(vec![input; ticks.parse().ok()?]);
    }
    Some(all)
}

/// What draws the pictures. It's told of the world like in the game.
struct Viewer {
    renderer: Renderer,
    teller: Teller,
    seen: Seen,
}

impl Viewer {
    fn update(&mut self, sim: &Sim) {
        self.seen.learn(self.teller.tell(sim, Vec::new(), usize::MAX));
        // However long it really took.
        self.renderer.update(&self.seen, TICK);
        for question in self.renderer.ask(&self.seen) {
            self.renderer.learn(&sim.answer(&question));
        }
        self.renderer.finish_uploads();
    }

    /// Let time pass until everything is loaded, and then wait until it's drawn. Something always changes somewhere, so
    /// if time went on, it could take minutes for all of it to be drawn at once.
    fn load(&mut self, sim: &mut Sim) {
        loop {
            sim.tick(&Input::default());
            self.update(sim);
            if sim.world.is_settled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        sim.finish_far_view();
        self.settle(sim);
    }

    /// Wait until everything is drawn as it is now.
    fn settle(&mut self, sim: &Sim) {
        loop {
            self.update(sim);
            if self.renderer.is_settled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

pub fn take(options: &mut Options) {
    let (width, height) = options.size.unwrap_or(SIZE);
    if let Some(Screen::Menu(menu)) = &mut options.hud
        && menu.globe.is_some()
    {
        let origin = options.origin.unwrap_or(SEED.into());
        return take_globe(&options.file, menu, (width, height), origin, options.look, options.globe_far);
    }
    let mut sim = match &options.save {
        Some(file) => crate::edit::open(file).expect("couldn't load the save"),
        None => Sim::new(options.origin.unwrap_or(SEED.into()), LOAD_RADIUS),
    };
    if let Some([x, z, reach]) = options.clear {
        sim.clear_trees(x, z, reach);
    }
    for &(sapling, x, z, stage, height) in &options.grow {
        sim.world.prepare(x, z);
        let ground = glam::IVec3::new(x, sim.world.land.ground(x, z), z);
        assert!(sim.grow_to(ground, sapling, stage, height), "there's no room for a tree");
    }
    if let Some(hour) = options.hour {
        sim.time = f64::from(hour) / 24.0 * DAY;
        // With the snow there is by then.
        let reloaded = Sim::load(&sim.save(), LOAD_RADIUS);
        sim = reloaded.expect("couldn't load what was just saved");
        let p = sim.entities.me.player.pos.floor();
        if options.save.is_none() {
            sim.entities.me.player.pos = sim.world.prepare(p.x as i32, p.z as i32);
        }
    }
    if let Some(corners) = options.ground {
        return scout::print_ground(&mut sim, corners);
    }
    if let Some(hours) = options.grass {
        sim.world.let_grow(hours as f32 / 24.0);
    }
    if let Some((x, z)) = options.at.or(options.eye.map(|e| (e.x.floor(), e.z.floor()))) {
        // As hurt as they were.
        let health = sim.entities.me.player.health;
        sim.entities.me.player = Player::at(sim.world.prepare(x as i32, z as i32));
        sim.entities.me.player.health = health;
    }
    if !options.animals.is_empty() || options.burrow.is_some() {
        sim.animals.spawning = false;
        sim.entities.animals.clear();
    }
    for &item in &options.wear {
        sim.entities.me.inventory.add(item, 1);
        sim.entities.me.inventory.send_across(0);
    }
    if let Some(item) = options.off_hand {
        sim.entities.me.inventory.add(item, 1);
        sim.entities.me.inventory.swap_hands();
    }
    for &item in &options.carry {
        sim.entities.me.inventory.add(item, 1);
    }
    if let Some((item, count)) = options.bait {
        sim.entities.me.inventory.add(item, count);
        let slot = sim
            .entities
            .me
            .inventory
            .slots()
            .iter()
            .position(|s| s.is_some_and(|s| s.0 == item))
            .expect("there's room");
        sim.entities.me.inventory.lift(slot, false);
        let selected = sim.entities.me.inventory.selected();
        sim.entities.me.inventory.put_down(selected, false);
        sim.clear_cursor();
    }
    if options.nest.is_some() {
        // Chicks are there as land loads.
        sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    }
    sim.entities.me.player.look(options.look.0.to_radians(), options.look.1.to_radians());
    know_weather(&mut sim);

    sim.collapses = !options.still;

    let (adapter, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let seen = Seen::new(LOAD_RADIUS);
    let mut renderer = Renderer::new(device.clone(), queue.clone(), &seen.world.land, FORMAT, width, height);
    renderer.settings = options.settings;
    // All that's in it has to be generated, unless it's in the save. With a shorter view distance, that's a lot quicker.
    sim.world.see_far(renderer.settings.view_distance() as i32 / taiga_sim::chunk::SIZE + 1);
    let mut viewer = Viewer { renderer, teller: Teller::default(), seen };
    viewer.load(&mut sim);
    if let Some((kind, (x, z))) = options.burrow {
        let near = glam::Vec3::new(x, sim.entities.me.player.pos.y, z);
        let (start, bed) = sim.settle(kind, near.into()).expect("there's no place for a burrow");
        println!("a burrow from {start} to {bed}");
        let mut animal = Animal::at(kind, bed);
        (animal.asleep, animal.hibernating) = (true, true);
        animal.food = options.animals_fed.unwrap_or(animal.food);
        sim.entities.animals.push(animal);
        viewer.settle(&sim);
    }
    if let Some(layers) = options.snow {
        sim.world.add_snow(layers);
        viewer.load(&mut sim);
    }
    put(&mut sim, &options.put);
    for &(item, count, at) in &options.store {
        if sim.world.at(at).is_some_and(Block::has_slots) {
            let free = (0..TABLE_SLOTS).filter(|&slot| sim.tables.get(&at).is_none_or(|laid| laid.0[slot].is_none()));
            for slot in free.take(count as usize).collect::<Vec<_>>() {
                sim.lay_on_table(at, slot, Stack::new(item, 1));
            }
            continue;
        }
        if let Some(ore) = sim.crates.get_mut(&at).filter(|_| item == Item::Charcoal) {
            ore.charcoal += count;
            continue;
        }
        let stored = Stored::of(Stack::new(item, count));
        sim.crates.insert(at, stored);
    }
    if let Some(days) = options.dragons_laid {
        lay_dragon_eggs(&mut sim, days);
    }
    if let Some(seconds) = options.wait {
        sim.collapses = true;
        pass(&mut sim, seconds);
        options.away.into_iter().for_each(|days| go_away(&mut viewer, &mut sim, days));
        viewer.settle(&sim);
    }
    if let Some(file) = &options.write {
        return crate::edit::write(&mut sim, file);
    }
    if let Some(kind) = options.nest {
        let (eye, look) = view_of_nest(&sim, kind).expect("there's no such nest that can be seen");
        options.eye = Some(eye);
        sim.entities.me.player.look_along(look);
    }
    if let Some((far, robbed)) = options.hive {
        let count = sim.hives.len();
        let distance = |h: &taiga_sim::bees::Hive| h.middle().distance(sim.entities.me.player.pos);
        let hives =
            sim.around.hives.iter_mut().filter(|h| !h.gone && sim.around.world.at(h.place).is_some_and(Block::is_hive));
        let hive = hives.min_by(|a, b| distance(a).total_cmp(&distance(b))).expect("there's no bees' nest");
        println!("of {} bees' nests, one is at {}, with {} flowers near it", count, hive.place, hive.flowers);
        hive.angry = robbed;
        let away = -hive.side.as_vec3() + hive.side.as_vec3().cross(glam::Vec3::Y) * 0.5;
        let eye = hive.middle() + away.normalize() * far + glam::Vec3::Y * -1.2;
        let look = (hive.middle() - eye).normalize();
        options.eye = Some(eye.raw());
        sim.entities.me.player.look_along(look);
        pass(&mut sim, TICK);
    }
    if !options.then_put.is_empty() {
        put(&mut sim, &options.then_put);
        pass(&mut sim, options.then_wait);
        options.away.into_iter().for_each(|days| go_away(&mut viewer, &mut sim, days));
        viewer.settle(&sim);
    }
    if let Some(fuel) = options.fuel {
        sim.fires.values_mut().for_each(|left| *left = fuel);
        sim.tick(&Input::default());
        viewer.settle(&sim);
    }
    if let Some(seconds) = options.pump {
        for _ in 0..(seconds / TICK) as u32 {
            sim.tick(&Input { use_held: true, ..Default::default() });
        }
        put(&mut sim, &options.pumped_put);
        pass(&mut sim, options.pumped_wait);
        viewer.settle(&sim);
    }
    if let Some(progress) = options.dig {
        let done =
            |sim: &Sim| sim.carcass_in_reach().map_or(sim.entities.me.hands.progress, |i| sim.entities.animals[i].cut);
        while done(&sim) < progress {
            sim.tick(&Input { dig: true, ..Default::default() });
            assert!(done(&sim) > 0.0, "there's nothing to dig, or it broke");
        }
    }
    if let Some(seconds) = options.asleep {
        sim.tick(&Input { use_held: true, ..Default::default() });
        while sim.entities.me.sleep.as_ref().expect("the player can't sleep").time < seconds {
            sim.tick(&Input::default());
        }
        viewer.update(&sim);
    }
    // However long that took.
    if let Some(hour) = options.hour {
        sim.time = f64::from(hour) / 24.0 * DAY;
        know_weather(&mut sim);
        if let Some(name) = &options.conjure {
            sim.conjure(name);
            sim.time += 30.0;
            know_weather(&mut sim);
        }
    }
    sim.entities.me.hands.shield_rests = options.shield_rests;
    sim.entities.me.vitals.without_air = options.without_air;
    if let Some(warmth) = options.warmth {
        sim.entities.me.vitals.warmth = warmth;
    }
    if let Some(seconds) = options.out_for {
        (sim.entities.me.death, sim.entities.me.out_for) = (Some(taiga_sim::death::Hazard::Cold.into()), seconds);
        (sim.entities.me.player.health, sim.entities.me.vitals.warmth) = (0.0, 0.0);
    }
    if let Some((ago, health)) = options.hurt {
        (sim.entities.me.since_hurt, sim.entities.me.player.health) = (ago, health);
    }
    if let Some(at) = options.flock {
        sim.add_flock(at.into(), 11, true, None);
    }
    // Now, so that they're where they were put.
    for (&(kind, [x, z, yaw, health, since_hit], height), young) in options.animals.iter().zip(&options.young) {
        let (cell_x, cell_z) = (x.floor() as i32, z.floor() as i32);
        let near = sim.entities.me.player.pos.y as i32;
        // The ground near the player's height, rather than the top of a tree.
        let ground = (near - 12..near + 4).rev().find(|&y| {
            let height = |y| sim.world.standing_height(cell_x, y, cell_z);
            height(y) > 0.0 && height(y + 1) == 0.0
        });
        // Under ice too.
        let ground = if kind.swims() { Some(sim.world.land.ground(cell_x, cell_z)) } else { ground };
        let y =
            ground.map_or(sim.entities.me.player.pos.y, |y| y as f32 + sim.world.standing_height(cell_x, y, cell_z));
        let y = if options.animals_on_top { sim.world.prepare(cell_x, cell_z).y } else { y };
        let floats = sim
            .world
            .place_to_float(glam::Vec2::new(x, z).into())
            .filter(|_| matches!(kind, Kind::Beaver | Kind::Goose));
        let y = height.unwrap_or(floats.map_or(y, |p| p.y));
        let mut animal = Animal::at(kind, glam::Vec3::new(x, y, z));
        animal.carries = options.animals_carry;
        animal.asleep = options.animals_asleep;
        animal.food = options.animals_fed.unwrap_or(animal.food);
        if let Some(up) = options.animals_up {
            // Not all with their wings at the same height.
            (animal.pos.y, animal.airborne) = (animal.pos.y + up, 1.0 + x.abs());
            animal.hold_still();
        }
        if kind == Kind::Bat && options.animals_up.is_none() {
            animal.hang_up(&sim.world);
        }
        animal.yaw = yaw.to_radians();
        if let Some(rises) = options.animals_leap {
            animal.leap = Some(0.5);
            animal.velocity = (taiga_sim::heading::ahead(animal.yaw) * 3.0).with_y(rises);
        }
        animal.life.hearts = options.animals_hearts.unwrap_or(0.0);
        animal.attack = options.animals_attack;
        if let Some(milk) = options.animals_milk {
            (animal.life.tame, animal.life.milk) = (true, if *young { 0.0 } else { milk });
        }
        if let Some(shorn) = options.animals_shorn {
            (animal.life.tame, animal.life.shorn) = (true, if *young { 0.0 } else { shorn });
        }
        if let Some(owner) = options.animals_owned {
            (animal.life.tame, animal.life.owner) = (true, Some(PlayerId(owner)));
        }
        let is_ridden = kind == Kind::Moose && !*young && health > 0.0;
        if is_ridden && (options.animals_saddled || options.animals_ridden.is_some()) {
            (animal.life.tame, animal.life.saddled) = (true, true);
        }
        if *young {
            animal.life.age = options.animals_age.unwrap_or(1.0);
        }
        if kind == Kind::CaveSpider {
            let mut sides = [glam::Vec3::Y, glam::Vec3::X, glam::Vec3::Z].into_iter().flat_map(|side| [side, -side]);
            let up = sides.nth(options.spiders_on).unwrap_or(glam::Vec3::Y);
            animal = spiders::put_at(&sim.world, animal.pos.floor().as_ivec3(), up, animal.life);
            animal.yaw = yaw.to_radians();
        }
        if kind == Kind::Skeleton {
            let before = sim.entities.animals.iter().filter(|a| a.kind == kind).count();
            animal.stands = TALL * options.skeletons_up.get(before).copied().unwrap_or(1.0);
        }
        if kind == Kind::IceDragon {
            animal.life = Life::aged(options.dragons_age.unwrap_or(100.0));
            animal.too_warm = sim.weather().outdoors(animal.pos.raw()) > 0.0;
            if let Some(grip) = options.dragons_kill {
                let mut deer = Animal::at(Kind::Deer, animal.pos);
                (deer.health, deer.dead_for, deer.yaw) = (0.0, 10.0, animal.yaw + 1.2);
                deer.pos = match grip {
                    Grip::Eaten => animal.at_mouth(&sim.world, &deer),
                    _ => animal.in_claws(&deer),
                };
                deer.hold_still();
                animal.kill = Some(Kill::seen(grip));
                sim.entities.animals.push(deer);
            }
        }
        animal.health = health * animal.life.health(kind);
        (animal.since_hit, animal.dead_for) = (since_hit, since_hit);
        sim.entities.animals.push(animal);
    }
    if let [.., lives, comes] = &mut sim.entities.animals[..]
        && options.dragons_raid
    {
        lives.be_raided_by(comes, 1500);
        // Those that meet are looked for as others come and go.
        sim.animals.spawning = true;
    }
    for (i, name) in options.animals_named.iter().enumerate() {
        sim.entities.animals[i].life.tame = true;
        sim.give_name(i, name);
    }
    if let Some([x, z, yaw, crates]) = options.sled {
        let y = sim.world.prepare(x.floor() as i32, z.floor() as i32).y;
        let mut sled = Sled::at(glam::Vec3::new(x, y, z), yaw.to_radians());
        if options.sled_big {
            sled.kind = SledKind::BigSled;
        }
        sled.seat = options.sled_driven.is_some();
        let first = if sled.seat { 2 } else { 0 };
        load(&mut sled, first + crates as usize);
        sled.crates[..first].fill(None);
        for (i, animal) in sim.entities.animals.iter_mut().enumerate() {
            // Nobody else is called that.
            (animal.life.tame, animal.life.id) = (true, u32::MAX - i as u32);
            sled.ropes.push(Puller::Animal(animal.life.id));
        }
        sim.entities.sleds.push(sled);
    }
    for &[x, z, yaw, crates] in &options.carts {
        let (cell_x, cell_z) = (x.floor() as i32, z.floor() as i32);
        let top = sim.world.prepare(cell_x, cell_z).y;
        // Also under a roof.
        let is_rails = |y: &i32| sim.world.block(cell_x, *y, cell_z).is_some_and(|b| b.rails().is_some());
        let y = (0..=top as i32).rev().find(is_rails).map_or(top, |y| y as f32);
        let mut cart = Sled::cart_at(glam::Vec3::new(x, y, z), yaw.to_radians());
        load(&mut cart, crates as usize);
        sim.entities.sleds.push(cart);
    }
    for (at, cars) in &options.trains {
        put_train(&mut sim, *at, cars);
    }
    if !options.carts.is_empty() || !options.trains.is_empty() {
        // Until they've turned along with the rails.
        pass(&mut sim, 0.1);
    }
    if let Some(character) = options.characters.get(options.friends.len()) {
        sim.act(&Action::Become(character.clone()));
    }
    for (n, ([x, z, yaw, pitch], height, _, has)) in options.friends.iter().enumerate() {
        let id = PlayerId(n as u128 + 1);
        sim.join(id);
        sim.as_player(id, |sim| {
            let ground = sim.world.prepare(x.floor() as i32, z.floor() as i32);
            sim.entities.me.player = Player::at(glam::Vec3::new(*x, height.unwrap_or(ground.y), *z));
            sim.entities.me.player.look(yaw.to_radians(), pitch.to_radians());
            if let Some(character) = options.characters.get(n) {
                sim.act(&Action::Become(character.clone()));
            }
            // To have something in the list.
            sim.entities.me.times_died = [2, 0, 14][n % 3];
            // So that they can eat.
            sim.entities.me.vitals.food = 50.0;
            for &item in has {
                let slot = sim.entities.me.inventory.slots().iter().position(Option::is_none).expect("there's room");
                // One for each hand.
                if item.tool() == Some(taiga_sim::Tool::ClimbingPick) && sim.entities.me.inventory.holds(item) {
                    sim.entities.me.inventory.swap_hands();
                }
                sim.entities.me.inventory.add(item, 1);
                if taiga_sim::worn_in(item).is_some() {
                    sim.entities.me.inventory.send_across(slot);
                }
            }
        });
    }
    let mut rowers = (1..=options.friends.len() as u128).map(PlayerId);
    options.boats.iter().for_each(|boat| boat.launch(&mut sim, &mut rowers));
    if let Some(by_player) = options.carts_ridden {
        let mut riders = by_player.then_some(sim.entities.me.id).into_iter().chain(&mut rowers);
        for cart in
            sim.entities.sleds.iter_mut().filter(|s| s.kind.has_wheels() && s.crates.iter().all(Option::is_none))
        {
            cart.rider = riders.next();
        }
        pass(&mut sim, 0.5);
    }
    if let Some(by_player) = options.sled_driven {
        let driver = if by_player { sim.entities.me.id } else { PlayerId(1) };
        let yaw = sim.entities.sleds[0].yaw;
        sim.entities.sleds[0].rider = Some(driver);
        sim.as_player(driver, |sim| (sim.entities.me.player.seated, sim.entities.me.player.yaw) = (true, yaw));
        pass(&mut sim, 0.2);
    }
    if let Some(by_player) = options.animals_ridden {
        let mut riders = by_player.then_some(sim.entities.me.id).into_iter().chain(&mut rowers);
        let saddled = (0..sim.entities.animals.len()).filter(|&i| sim.entities.animals[i].life.saddled);
        for i in saddled.collect::<Vec<_>>() {
            riders.next().and_then(|id| sim.as_player(id, |sim| sim.get_on(i)));
        }
        pass(&mut sim, 0.5);
    }
    for (n, (_, _, input, _)) in options.friends.iter().enumerate() {
        let ticks = (options.friends_do.unwrap_or(FRIENDS_DO) / TICK).round() as u32;
        sim.as_player(PlayerId(n as u128 + 1), |sim| (0..ticks).for_each(|_| sim.tick(input)));
    }
    put(&mut sim, &options.last_put);
    if let Some(seconds) = options.friends_cast {
        let fishes = |has: &[Item]| has.contains(&Item::FishingRod);
        let who = options.friends.iter().enumerate().filter(|(_, f)| fishes(&f.3));
        who.for_each(|(n, _)| staging::cast(&mut sim, PlayerId(n as u128 + 1), seconds));
    }
    if let Some(seconds) = options.last_wait {
        pass(&mut sim, seconds);
    }
    if let Some(hour) = options.moment {
        sim.time = hour / 24.0 * DAY;
        know_weather(&mut sim);
    }
    sim.forced_weather = options.weather;
    viewer.seen.force_weather(options.weather);
    viewer.settle(&sim);
    if let Some(seconds) = options.eat {
        sim.entities.me.vitals.food = 50.0;
        // One more, to press it.
        for _ in 0..=(seconds / TICK) as u32 {
            sim.tick(&Input { use_held: true, ..Default::default() });
        }
    }
    if let Some(seconds) = options.aim {
        // One more, to press it.
        for _ in 0..=(seconds / TICK) as u32 {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
    }
    if let Some(seconds) = options.throw {
        for _ in 0..=(seconds / TICK) as u32 {
            sim.tick(&Input::default());
        }
    }
    if let Some(seconds) = options.cast {
        sim.tick(&Input { use_held: true, ..Default::default() });
        for _ in 0..(seconds / TICK) as u32 {
            sim.tick(&Input::default());
        }
        let line = sim.entities.me.line.as_ref().expect("there's no rod, or it was pulled out");
        println!("the float is at {}, {}", line.pos, if line.bitten.is_some() { "bitten" } else { "not bitten" });
    }
    if let Some(seconds) = options.walk {
        let use_held = sim.entities.me.inventory.climbing_picks().is_some();
        for _ in 0..(seconds / TICK) as u32 {
            sim.tick(&Input { walk: glam::Vec2::Y, use_held, ..Default::default() });
        }
        // Or what draws this wouldn't be told: it would be thought to know.
        sim.entities.me.player.velocity = glam::Vec3::ZERO;
    }
    if let Some((yaw, pitch)) = options.turn {
        sim.entities.me.player.look(yaw.to_radians(), pitch.to_radians());
    }
    if let Some(up) = options.up {
        let (x, z) = (sim.entities.me.player.pos.x.floor() as i32, sim.entities.me.player.pos.z.floor() as i32);
        sim.entities.me.player.pos.y = sim.world.land.ground(x, z) as f32 + 1.0 + up;
        sim.entities.me.player.hold_still();
    }
    if let Some(eye) = options.eye {
        // From in there, all that's solid would be see-through, down to the sky under the world.
        let within = sim.world.at(eye.floor().as_ivec3()).filter(|b| b.is_opaque());
        let within = within.filter(|_| !sim.world.is_in_loose_snow(eye.into()));
        assert!(within.is_none(), "--eye {eye} is inside a block: {within:?}");
        sim.entities.me.player.pos = (eye - glam::Vec3::Y * EYE_HEIGHT).into();
        sim.entities.me.player.hold_still();
    }
    if options.unnoticed {
        sim.rules.cheats = true;
        sim.act(&Action::Spectate);
    }
    // They're somewhere else now than where what draws this had them.
    sim.notice_move();
    let renderer = &mut viewer.renderer;
    renderer.sight = options.sight;
    renderer.perspective = options.perspective;
    renderer.debug = options.debug;
    let unmissed = || Graphics { card: adapter.get_info().name, missed: None };
    renderer.graphics = options.graphics.clone().unwrap_or_else(unmissed);
    if let Some(Screen::Menu(menu)) = &mut options.hud {
        menu.slow_card = renderer.graphics.warning();
    }
    renderer.lists_players = options.lists_players;
    renderer.flow.renew();
    // It has no time to fade.
    renderer.glow = Glow::default();
    let updates = match options.sight {
        Sight::Stress => Stress::UPDATES,
        Sight::Thermal => Thermal::UPDATES,
        Sight::Plain | Sight::Flow => 1,
    };
    for _ in 0..updates {
        viewer.update(&sim);
    }
    let lodges = sim.animals.ecology.lodges.all.iter().map(|l| (l.middle, l.out));
    let nearest = lodges.min_by_key(|l| off(l.0, sim.entities.me.player.pos.floor().as_ivec3()).length_squared());
    if let Some((middle, out)) = nearest {
        println!("the nearest lodge is at {middle}, with its entrance {out} of that");
    }
    println!("at {} looking {}", sim.entities.me.player.pos, sim.entities.me.player.look_direction());

    let texture = picture(&device, (width, height));
    if let Some(items) = &options.chest {
        let chest = sim.target().map(|t| t.pos).filter(|p| sim.world.at(*p).is_some_and(Block::is_chest));
        sim.entities.me.open_chest = chest.map(taiga_sim::OpenChest::At);
        assert!(sim.entities.me.open_chest.is_some(), "there's no chest");
        for &(item, count) in items {
            let free = sim.entities.me.inventory.slots().iter().position(Option::is_none).expect("there's room");
            sim.entities.me.inventory.add(item, count);
            sim.with_chest(|sim| sim.entities.me.inventory.send_across(free));
        }
    }
    if let Some(Screen::Inventory(open)) = &mut options.hud {
        open.book.update(&sim.entities.me.inventory, &hud::Layout::new((width, height)), open.cursor);
    }
    if let Some(Screen::Feats(page)) = &mut options.hud {
        page.cursor = options.cursor.into();
        page.press(&hud::Layout::new((width, height)));
    }
    if let Some(Screen::Map(map)) = &mut options.hud {
        *map = Map::new(sim.entities.me.player.pos.raw(), options.cursor.into(), options.settings);
        options.map_at.into_iter().for_each(|at| map.look_at(at.into()));
        if let Some([yaw, pitch, far]) = options.map_torus {
            map.orbit = Orbit::new(yaw.to_radians(), pitch.to_radians(), far);
        }
        for _ in 0..options.zoom_out {
            map.zoom_out();
        }
        sim.entities.me.waypoints.append(&mut options.waypoints);
        (0..options.public_waypoints).for_each(|i| sim.act(&Action::SetPublic(i, true)));
        for (n, waypoint) in options.friends_waypoints.iter().enumerate() {
            let friend = PlayerId((n % options.friends.len().max(1)) as u128 + 1);
            let place = |sim: &mut Sim| {
                sim.act(&Action::AddWaypoint(waypoint.clone()));
                sim.act(&Action::SetPublic(sim.entities.me.waypoints.len() - 1, true));
            };
            sim.as_player(friend, place).expect("there are friends");
        }
        if let Some(i) = options.edit_waypoint {
            map.edit(i);
        }
        sim.finish_map();
        // A new world only has them once it's set up to be played.
        sim.settle_dragons();
        Map::ASKS.iter().for_each(|question| map.learn(&sim.answer(question)));
        while !viewer.renderer.update_map(map, &viewer.seen) {
            for question in viewer.renderer.ask(&viewer.seen) {
                viewer.renderer.learn(&sim.answer(&question));
            }
            viewer.renderer.finish_uploads();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    if let Some(Screen::Naming(naming)) = &mut options.hud {
        *naming = Naming::of(&sim).expect("no animal is looked at that can be named");
    }
    if let Some(Screen::Writing(writing)) = &mut options.hud {
        *writing = Writing::of(&sim, sim.sign_to_write().expect("no sign is looked at"));
    }
    viewer.update(&sim);
    if let Some((count, speed)) = options.frames {
        let view = texture.create_view(&Default::default());
        let name = options.file.strip_suffix(".png").unwrap_or(&options.file);
        if !options.acts.is_empty() {
            let mut left = options.acts.iter().copied();
            for frame in 0..count as u32 {
                for _ in 0..options.frame_ticks.unwrap_or(1) {
                    let input = left.next().unwrap_or_default();
                    sim.tick(&input);
                    viewer.update(&sim);
                    viewer.seen.stand_as(&sim);
                    viewer.renderer.gait.pass(&viewer.seen, &input, TICK);
                }
                let Viewer { renderer, seen, .. } = &mut viewer;
                let camera = renderer.camera(seen, 1.0, true);
                renderer.show(&view, &camera, seen, options.hud.as_ref(), &Chat::default());
                develop(&format!("{name}-{frame:03}.png"), &device, &queue, &texture);
            }
            return;
        }
        for frame in 0..count as u32 {
            let frames_per_tick = if options.frame_ticks.is_some() { 1 } else { FRAMES_PER_TICK };
            let part = frame % frames_per_tick;
            for _ in 0..if part == 0 { options.frame_ticks.unwrap_or(1) } else { 0 } {
                let drives = |id: PlayerId| sim.entities.sleds.iter().any(|sled| sled.seat && sled.rider == Some(id));
                if sim.entities.me.player.rides.is_some() || drives(sim.entities.me.id) {
                    // What they ride goes, as fast as it does by itself.
                    sim.tick(&Input { walk: glam::Vec2::Y, run: speed > GALLOPS, ..Default::default() });
                    viewer.update(&sim);
                    continue;
                }
                let rider = sim.others().position(|p| p.player.rides.is_some() || drives(p.id));
                if let Some(n) = rider.filter(|_| speed == 0.0) {
                    let (_, _, input, _) = &options.friends[n];
                    sim.as_player(PlayerId(n as u128 + 1), |sim| sim.tick(&Input { run: true, ..*input }));
                    viewer.update(&sim);
                    continue;
                }
                pass(&mut sim, TICK);
                sim.entities.me.vitals.warmth = options.warmth.unwrap_or(sim.entities.me.vitals.warmth);
                // Where the eye was set to be, not where they fell to.
                let way = sim.entities.me.player.look_direction().with_y(0.0).normalize_or_zero();
                sim.entities.me.player.pos = sim.entities.me.player.previous_pos;
                sim.entities.me.player.pos += way * speed * TICK;
                sim.entities.me.player.velocity = glam::Vec3::ZERO;
                viewer.update(&sim);
            }
            let Viewer { renderer, seen, .. } = &mut viewer;
            let t = (part + 1) as f32 / frames_per_tick as f32;
            let mut camera = renderer.camera(seen, t, false);
            if options.warmth.is_none() {
                camera.cold = Cold::default();
            }
            renderer.show(&view, &camera, seen, None, &Chat::default());
            develop(&format!("{name}-{frame:03}.png"), &device, &queue, &texture);
        }
    }
    let Viewer { mut renderer, seen, .. } = viewer;
    let view = texture.create_view(&Default::default());
    // Not before all that takes long, or it would have faded.
    let mut chat = Chat::default();
    chat.hear(std::mem::take(&mut options.said));
    let mut draw = || {
        let mut camera = renderer.camera(&seen, 1.0, options.hud.as_ref().is_some_and(Screen::is_in_world));
        if options.eye.is_some() {
            // It isn't the player who's looking.
            camera.cold = Cold::default();
        }
        renderer.show(&view, &camera, &seen, options.hud.as_ref(), &chat);
    };
    draw();
    if options.time > 0 {
        let finish = || device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU failed");
        // Without waiting for each, or the GPU would get to rest in between, and slow down.
        let mut draw_all = || {
            let start = Instant::now();
            (0..options.time).for_each(|_| draw());
            let asked = start.elapsed();
            finish();
            (start.elapsed() / options.time, asked / options.time)
        };
        // It takes a while to speed up.
        draw_all();
        let (whole, asked) = draw_all();
        let name = adapter.get_info().name;
        println!("a frame takes {whole:.1?}, and {asked:.1?} to ask the GPU for it, on {name}");
    }

    develop(&options.file, &device, &queue, &texture);
}

/// Draw the page where a world is created, looked at from this far around it, and over it, in degrees. Or only the world,
/// if it's said from how far away.
fn take_globe(file: &str, menu: &mut Menu, size: (u32, u32), origin: Origin, look: (f32, f32), far: Option<f32>) {
    let (_, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let land = std::sync::Arc::new(taiga_sim::Land::new(origin));
    let mut renderer = Renderer::new(device.clone(), queue.clone(), &land, FORMAT, size.0, size.1);
    let globe = menu.globe.as_mut().expect("there's one on that page");
    globe.change(origin);
    if look != (0.0, 0.0) {
        globe.look_from(look.0, look.1);
    }
    if let Some(far) = far {
        globe.look_alone(far);
    }
    globe.wait();
    let texture = picture(&device, size);
    renderer.draw_globe(&texture.create_view(&Default::default()), menu);
    develop(file, &device, &queue, &texture);
}

/// What to draw into.
pub fn picture(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Write what was drawn to a file.
fn develop(file: &str, device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) {
    let size = texture.size();
    let (width, height) = (size.width, size.height);
    let bytes_per_row = width * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(bytes_per_row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: None };
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout },
        size,
    );
    queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |result| result.expect("couldn't read the picture back"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU failed");
    let pixels = buffer.get_mapped_range(..).expect("couldn't read the picture back");

    write(file, (width, height), &pixels);
}

/// How wide maps of the whole world are.
const WORLD: u32 = 1000;

/// Draw how high the ground is in the whole world.
pub fn take_heights(file: &str, origin: Origin) {
    let pixels = crate::map::draw_heights(&taiga_sim::Land::new(origin), WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw where animals can walk in the whole world.
pub fn take_ways(file: &str, origin: Origin) {
    let pixels = crate::map::draw_ways(&taiga_sim::Land::new(origin), WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw how much heat there is in the ground of the whole world, and the hot springs. Tells where those are, too.
pub fn take_geothermal(file: &str, origin: Origin) {
    let springs = origin.all_springs();
    let hot: Vec<_> = springs.iter().filter(|s| s.tier == taiga_sim::rivers::Tier::Hot).collect();
    println!("{} of {} springs are hot", hot.len(), springs.len());
    for s in &hot {
        println!("{},{},{}", s.x, s.y, s.z);
    }
    let hot: Vec<_> = hot.into_iter().map(|s| glam::IVec2::new(s.x, s.z)).collect();
    let pixels = crate::map::draw_geothermal(&taiga_sim::Land::new(origin), &hot, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw a map of the whole world, after so many hours.
pub fn take_world(file: &str, origin: Origin, hour: f64) {
    let land = taiga_sim::Land::new(origin);
    let pixels = crate::map::draw_world(&land, hour / 24.0 * DAY, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw the weather of the whole world, after so many hours.
pub fn take_weather(file: &str, origin: Origin, hour: f64) {
    let pixels = crate::map::draw_weather(origin, hour / 24.0 * DAY, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

pub fn write(file: &str, (width, height): (u32, u32), pixels: &[u8]) {
    let file = std::fs::File::create(file).expect("couldn't create the file");
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("couldn't write the file");
    writer.write_image_data(pixels).expect("couldn't write the file");
}

/// Some of all that can be said.
fn some_chat() -> Vec<Said> {
    let event = |what: &str| Said::Event(what.into());
    let message = |name: &str, text: &str| Said::Message { name: name.into(), text: text.into() };
    vec![
        event("Zoë joined."),
        message("Zoë", "Hello! Where is everyone?"),
        message("Bo", "At the lake east of the start, by the two big spruces. Bring some wood, it's getting cold"),
        event("A bear killed Bo."),
        event("Wolves killed a tame deer."),
        event("Bella is starving."),
        event("Ida left."),
        event("Zoë earned an advancement: Copper Age."),
    ]
}

/// Where a world is picked, with some of each kind, and what may go wrong.
fn menu_with_servers(value: &str) -> Menu {
    let ago = |hours: u64| SystemTime::now() - Duration::from_secs(hours * 3600);
    let mut menu = Menu::new(Page::Play, Settings::default());
    let world = |(name, day, hours): (&str, u32, u64)| Saved {
        path: name.into(),
        name: name.into(),
        day: Some(day),
        changed: Some(ago(hours)),
        release: None,
    };
    menu.worlds = [("Home", 37, 5), ("World 1", 2, 90)].map(world).into();
    let server = |(address, name, hours): (&str, Option<&str>, u64)| Server {
        address: address.into(),
        name: name.map(String::from),
        password: None,
        joined: ago(hours),
    };
    let servers = [("example.org", None, 1), ("203.0.113.7:25000", Some("Cabin"), 30)];
    menu.list_servers(servers.map(server).into());
    menu.list_nearby(vec![Nearby { name: "Long winter".into(), address: "192.168.1.24".into() }]);
    menu.select_last_played();
    let why = match value {
        "unlisted" => NOT_LISTED,
        "full" => "it's full (8 of 8 players). Try again later",
        "version" => "it needs version dev-1a2b3c4d, and you have dev-5e6f7a8b",
        "starting" => "it's still starting up (40%). Try again soon",
        _ => return menu,
    };
    (menu.error, menu.needs_id) = (Some(format!("Couldn't join: {why}")), value == "unlisted");
    menu
}
