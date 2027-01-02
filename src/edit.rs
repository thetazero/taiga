//! Commands to look around in a world, change it, and bring things and players from others, from a script. See
//! `docs/editing-worlds.md`.

use crate::scout::print_ground;
use crate::settings::Identity;
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use taiga_sim::animals::Kind;
use taiga_sim::character::type_name;
use taiga_sim::climate::{DAYS_IN_YEAR, time_of, year_and_day};
use taiga_sim::food::Stored;
use taiga_sim::regions::real::number;
use taiga_sim::save::Schematic;
use taiga_sim::signs::{LETTERS, ROWS, type_on};
use taiga_sim::tables::TABLE_SLOTS;
use taiga_sim::torches::Placed;
use taiga_sim::torus::near;
use taiga_sim::{
    Block, Chest, DAY, Input, Inventory, Item, LOAD_RADIUS, Me, Origin, Player, PlayerId, Point, Rules, Sim, Stack,
    TICK, kept, worlds,
};

pub const USAGE: &str = "\
       taiga edit (--save FILE | --seed SEED) [--out FILE] [--player ID] --script FILE
       (looks around in a world and changes it, as a script says: see docs/editing-worlds.md)";

/// More than this at once is likely a typo.
const MOST: i64 = 2_000_000;
/// How many places of each block are told.
const MOST_TOLD: usize = 40;
/// How long the fire of a script burns if it doesn't say, in hours.
const FIRE_HOURS: f32 = 10.0;
const WAYS: [&str; 4] = ["north", "east", "south", "west"];

/// Two opposite corners.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Area(IVec3, IVec3);

impl Area {
    fn new(a: IVec3, b: IVec3) -> Result<Self, String> {
        let area = Self(a.min(b), a.max(b));
        let size = (area.1 - area.0 + 1).as_i64vec3();
        if size.element_product() > MOST { Err(format!("that's over {MOST} blocks")) } else { Ok(area) }
    }

    /// From the bottom up.
    fn cells(self) -> impl Iterator<Item = IVec3> {
        let Self(a, b) = self;
        (a.y..=b.y).flat_map(move |y| (a.z..=b.z).flat_map(move |z| (a.x..=b.x).map(move |x| IVec3::new(x, y, z))))
    }

    /// Those on its four sides.
    fn walls(self) -> impl Iterator<Item = IVec3> {
        let Self(a, b) = self;
        self.cells().filter(move |p| p.x == a.x || p.x == b.x || p.z == a.z || p.z == b.z)
    }

    fn at(self, origin: IVec3) -> Self {
        Self(self.0 + origin, self.1 + origin)
    }

    /// `p` may be on the other side of the seam.
    fn contains(self, p: IVec3) -> bool {
        let p = near(p, self.0);
        p.cmpge(self.0).all() && p.cmple(self.1).all()
    }

    fn contains_point(self, p: Point) -> bool {
        // What stands on a block may be a bit lower than its top.
        self.contains((p + Vec3::Y * 0.01).floor().as_ivec3())
    }
}

/// A line of a script. Places are from its origin.
#[derive(Clone, PartialEq, Debug)]
enum Command {
    /// What places are from, from then on. Without a height, it's on top of what's there.
    Origin(i32, Option<i32>, i32),
    OriginAtPlayer,
    Fill(Area, Block),
    Walls(Area, Block),
    Replace(Area, Block, Block),
    Copy(Area, IVec3),
    ClearTrees(i32, i32, i32),
    /// Its foot, and which way its head is from there: which of `WAYS`.
    Bed(IVec3, usize),
    Door(IVec3),
    Fire(IVec3, f32),
    Chest(Block, IVec3, Vec<(u32, Item)>),
    Store(IVec3, u32, Item),
    /// How high it is between two corners.
    Ground([i32; 4]),
    /// On a sign that's there.
    Write(IVec3, String),
    /// Where they stand, and which way they look, in degrees.
    Player(Vec3, Option<(f32, f32)>),
    Give(u32, Item),
    Wear(Item),
    Empty,
    Heal,
    Hour(f64),
    Cheats(bool),
    Wait(f32),
    Show(Area),
    /// What's in and on the blocks, what lies there, and tame animals.
    List(Area),
    /// Blocks with this in their name.
    Find(String),
    Who,
    Players,
    Export(Area, PathBuf),
    Paste(Paste),
    /// Who, from which world, to where, and which way they look, in degrees.
    BringPlayer(PlayerId, PathBuf, Vec3, Option<(f32, f32)>),
    OwnBed(PlayerId, IVec3),
    /// A tame animal, and what it's called, if anything.
    Tame {
        at: IVec3,
        kind: Kind,
        young: bool,
        name: String,
    },
    /// As many as are missing in the whole world of what a new one has.
    Wild(Kind),
    /// The year and the day in it, as the game shows them, and the hour, if that's to change too.
    Date(u32, u32, Option<f64>),
}

#[derive(Clone, PartialEq, Debug)]
struct Paste {
    /// Where its lowest corner goes, once it's turned.
    at: IVec3,
    file: PathBuf,
    /// Quarter turns to the right, seen from above.
    turns: u8,
    /// Blocks in it that are left out.
    skip: Vec<Block>,
}

impl Paste {
    /// `X,Y,Z FILE [turns N] [skip BLOCK, BLOCK]`
    fn parse(s: &str) -> Result<Self, String> {
        let (at, rest) = word(s);
        let (file, mut rest) = path(rest)?;
        let mut paste = Self { at: place(at)?, file, turns: 0, skip: Vec::new() };
        if let ("turns", after) = word(rest) {
            let (turns, after) = word(after);
            paste.turns = turns.parse().ok().filter(|t| *t < 4).ok_or("it takes 0 to 3 turns")?;
            rest = after;
        }
        match word(rest) {
            ("", _) => {}
            ("skip", names) => {
                paste.skip = names.split(',').map(|name| block(name.trim())).collect::<Result<_, _>>()?
            }
            _ => return Err("paste takes X,Y,Z FILE, then turns N, then skip BLOCK, BLOCK".into()),
        }
        Ok(paste)
    }
}

/// A file, in quotes if there are spaces in it, and what's after it. It's from the folder that this was started in, which
/// the game leaves later.
fn path(s: &str) -> Result<(PathBuf, &str), String> {
    let (file, rest) = match s.trim().strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').ok_or("there's no quote at the end of the file")?,
        None => word(s),
    };
    Ok((std::path::absolute(file).map_err(|_| "it needs a file")?, rest.trim()))
}

fn player_id(s: &str) -> Result<PlayerId, String> {
    s.parse().map_err(|()| format!("{s:?} isn't a player: `players` lists them"))
}

pub fn numbers<T: std::str::FromStr, const N: usize>(s: &str) -> Result<[T; N], String> {
    let all: Option<Vec<T>> = s.split(',').map(|n| n.trim().parse().ok()).collect();
    all.and_then(|all| all.try_into().ok()).ok_or_else(|| format!("{s:?} isn't {N} numbers with commas in between"))
}

fn place(s: &str) -> Result<IVec3, String> {
    numbers::<i32, 3>(s).map(IVec3::from)
}

fn block(name: &str) -> Result<Block, String> {
    Block::named(name).ok_or_else(|| format!("there's no block called {name:?}"))
}

fn item(name: &str) -> Result<Item, String> {
    Item::named(name).ok_or_else(|| format!("there's no item called {name:?}"))
}

fn tamable(name: &str) -> Result<Kind, String> {
    let is = |kind: &Kind| kind.is_tamable() && kind.name() == name;
    Kind::ALL.into_iter().find(is).ok_or_else(|| format!("there's no animal called {name:?} that gets tame"))
}

fn wild(name: &str) -> Result<Kind, String> {
    let is = |kind: &Kind| number(*kind).is_some() && kind.name() == name;
    Kind::ALL
        .into_iter()
        .find(is)
        .ok_or_else(|| format!("there's no animal called {name:?} that lives all over the world"))
}

fn hour(s: &str) -> Result<f64, String> {
    s.parse().ok().filter(|h| (0.0..24.0).contains(h)).ok_or_else(|| "an hour is from 0 to 24".into())
}

/// Like `12 arrow`, or `arrow` for one.
fn some(s: &str) -> Result<(u32, Item), String> {
    let s = s.trim();
    match s.split_once(' ').and_then(|(n, name)| Some((n.parse().ok()?, name.trim()))) {
        Some((count, name)) => Ok((count, item(name)?)),
        None => Ok((1, item(s)?)),
    }
}

/// The next word, and what's after it.
fn word(s: &str) -> (&str, &str) {
    let s = s.trim();
    let (first, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    (first, rest.trim())
}

/// Two corners, and what's after them.
fn area(s: &str) -> Result<(Area, &str), String> {
    let (a, rest) = word(s);
    let (b, rest) = word(rest);
    Ok((Area::new(place(a)?, place(b)?)?, rest))
}

impl Command {
    /// Nothing, if the line is empty or a comment.
    fn parse(line: &str) -> Result<Option<Self>, String> {
        // That can be on a sign.
        let has_comment = word(line.trim()).0 != "write";
        let line = if has_comment { line.split('#').next().unwrap_or_default() } else { line }.trim();
        if line.is_empty() {
            return Ok(None);
        }
        let (name, rest) = word(line);
        let command = match name {
            "origin" if rest == "player" => Self::OriginAtPlayer,
            "origin" => match numbers::<i32, 3>(rest) {
                Ok([x, y, z]) => Self::Origin(x, Some(y), z),
                Err(_) => {
                    let [x, z] = numbers(rest).map_err(|_| "origin takes X,Y,Z or X,Z or player")?;
                    Self::Origin(x, None, z)
                }
            },
            "fill" => area(rest).and_then(|(area, name)| Ok(Self::Fill(area, block(name)?)))?,
            "walls" => area(rest).and_then(|(area, name)| Ok(Self::Walls(area, block(name)?)))?,
            "replace" => {
                let (area, names) = area(rest)?;
                let (from, to) = names.split_once("->").ok_or("replace takes two corners and BLOCK -> BLOCK")?;
                Self::Replace(area, block(from.trim())?, block(to.trim())?)
            }
            "copy" => area(rest).and_then(|(area, to)| Ok(Self::Copy(area, place(to)?)))?,
            "clear-trees" => {
                let [x, z, radius] = numbers(rest)?;
                Self::ClearTrees(x, z, radius)
            }
            "bed" => {
                let (foot, way) = word(rest);
                let way = WAYS.iter().position(|w| *w == way).ok_or("a bed's head is north, east, south or west")?;
                Self::Bed(place(foot)?, way)
            }
            "door" => Self::Door(place(rest)?),
            "fire" => {
                let (at, hours) = word(rest);
                let hours = if hours.is_empty() { Ok(FIRE_HOURS) } else { hours.parse() };
                Self::Fire(place(at)?, hours.map_err(|_| "fire takes X,Y,Z and for how many hours it burns")?)
            }
            "chest" | "stone-chest" => {
                let kind = if name == "chest" { Block::Chest } else { Block::StoneChest };
                let (at, items) = word(rest);
                let items = items.split(',').filter(|s| !s.trim().is_empty()).map(some).collect::<Result<_, _>>()?;
                Self::Chest(kind, place(at)?, items)
            }
            "store" => {
                let (at, what) = word(rest);
                let (count, item) = some(what)?;
                Self::Store(place(at)?, count, item)
            }
            "ground" => Self::Ground(numbers(rest)?),
            "write" => {
                let (at, text) = word(rest);
                let (mut written, text) = (String::new(), text.trim().replace(" | ", "\n"));
                type_on(&mut written, &text);
                if written != text {
                    return Err(format!(
                        "a sign has {ROWS} rows of {LETTERS} letters, and only letters that names can have"
                    ));
                }
                Self::Write(place(at)?, written)
            }
            "player" => {
                let (at, look) = word(rest);
                let look = (!look.is_empty()).then(|| numbers::<f32, 2>(look)).transpose()?;
                Self::Player(numbers::<f32, 3>(at)?.into(), look.map(|[yaw, pitch]| (yaw, pitch)))
            }
            "give" => some(rest).map(|(count, item)| Self::Give(count, item))?,
            "wear" => Self::Wear(item(rest)?),
            "empty" => Self::Empty,
            "heal" => Self::Heal,
            "hour" => Self::Hour(hour(rest)?),
            "cheats" => match rest {
                "on" => Self::Cheats(true),
                "off" => Self::Cheats(false),
                _ => return Err("cheats are on or off".into()),
            },
            "wait" => Self::Wait(rest.parse().map_err(|_| "wait takes seconds")?),
            "show" => Self::Show(area(rest)?.0),
            "list" => Self::List(area(rest)?.0),
            "find" if rest.is_empty() => return Err("find takes what's in the name of a block".into()),
            "find" => Self::Find(rest.into()),
            "who" => Self::Who,
            "players" => Self::Players,
            "export" => {
                let (area, rest) = area(rest)?;
                match path(rest)? {
                    (file, "") => Self::Export(area, file),
                    _ => return Err("a file with spaces in it has to be in quotes".into()),
                }
            }
            "paste" => Self::Paste(Paste::parse(rest)?),
            "bring-player" => {
                let (id, rest) = word(rest);
                let (file, rest) = path(rest)?;
                let (at, look) = word(rest);
                let look = (!look.is_empty()).then(|| numbers::<f32, 2>(look)).transpose()?;
                let at = numbers::<f32, 3>(at)?.into();
                Self::BringPlayer(player_id(id)?, file, at, look.map(|[yaw, pitch]| (yaw, pitch)))
            }
            "own-bed" => {
                let (id, at) = word(rest);
                Self::OwnBed(player_id(id)?, place(at)?)
            }
            "tame" => {
                let (at, rest) = word(rest);
                let (young, rest) = match word(rest) {
                    ("young", rest) => (true, rest),
                    _ => (false, rest),
                };
                let (kind, name) = word(rest);
                let kind = tamable(kind)?;
                let mut called = String::new();
                type_name(&mut called, name);
                if called != name {
                    return Err(format!("{name:?} is too long for a name, or has letters that names can't have"));
                }
                Self::Tame { at: place(at)?, kind, young, name: called }
            }
            "wild" => Self::Wild(wild(rest)?),
            "date" => {
                let (date, at) = word(rest);
                let [year, day] = numbers(date)?;
                if day == 0 || day > DAYS_IN_YEAR {
                    return Err(format!("a year has {DAYS_IN_YEAR} days, from 1"));
                }
                Self::Date(year, day, (!at.is_empty()).then(|| hour(at)).transpose()?)
            }
            _ => return Err(format!("there's no command called {name:?}")),
        };
        Ok(Some(command))
    }
}

/// All of a script's commands, and which lines they're on. What's wrong is told at once, before anything is done.
fn parse(script: &str) -> Result<Vec<(usize, Command)>, String> {
    let (mut commands, mut wrong) = (Vec::new(), Vec::new());
    for (n, line) in (1..).zip(script.lines()) {
        match Command::parse(line) {
            Ok(command) => commands.extend(command.map(|command| (n, command))),
            Err(error) => wrong.push(format!("line {n}: {error}")),
        }
    }
    if wrong.is_empty() { Ok(commands) } else { Err(wrong.join("\n")) }
}

/// Put a block there, with what it needs to work. What was in the one before is gone.
pub fn put(sim: &mut Sim, p: IVec3, block: Block) {
    sim.forget_things(p);
    if block == Block::Air {
        sim.world.empty(p);
    }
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

/// Let time pass, which doesn't harm the player.
pub fn pass(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds / TICK) as u32 {
        sim.heal();
        sim.tick(&Input::default());
    }
}

/// Put things on a table or a shelf, each in the next slot, or else in a crate, a rack, a cast or a pot.
fn store(sim: &mut Sim, at: IVec3, count: u32, item: Item) {
    if sim.world.at(at).is_some_and(Block::has_slots) {
        let free = (0..TABLE_SLOTS).filter(|&slot| sim.tables.get(&at).is_none_or(|laid| laid.0[slot].is_none()));
        for slot in free.take(count as usize).collect::<Vec<_>>() {
            sim.lay_on_table(at, slot, Stack::new(item, 1));
        }
    } else {
        sim.crates.insert(at, Stored::of(Stack::new(item, count)));
    }
}

/// Fails if it doesn't all fit.
fn add(inventory: &mut Inventory, item: Item, count: u32) -> Result<(), String> {
    let before = inventory.count(item);
    inventory.add(item, count);
    let added = inventory.count(item) - before;
    if added == count { Ok(()) } else { Err(format!("there's only room for {added} of {count} {}", item.name())) }
}

/// Each layer from the top, as letters, and what those are. North is up.
fn show(sim: &mut Sim, area: Area) {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let Area(a, b) = area;
    sim.world.prepare_all(a, b);
    let mut names = BTreeMap::<&str, char>::new();
    for y in (a.y..=b.y).rev() {
        println!("height {y}, from {},{}:", a.x, a.z);
        for z in a.z..=b.z {
            let line = (a.x..=b.x).map(|x| match sim.world.at(IVec3::new(x, y, z)) {
                None | Some(Block::Air) => '.',
                Some(block) => {
                    let next = LETTERS.get(names.len()).map_or('?', |&l| l as char);
                    *names.entry(block.name()).or_insert(next)
                }
            });
            println!("  {}", line.collect::<String>());
        }
    }
    names.iter().for_each(|(name, letter)| println!("{letter} {name}"));
}

fn tell_player(id: PlayerId, pos: Point, inventory: &Inventory) {
    println!("player {id} at {pos}, with {:.1} in all:", inventory.weight().max(0.0));
    for (item, count) in inventory.slots().iter().flatten() {
        println!("  {count} {}{}", item.name(), if inventory.wears(*item) { ", worn" } else { "" });
    }
}

fn list(sim: &Sim, area: Area) {
    let tell = |p: &IVec3, what: String| println!("at {},{},{}: {what}", p.x, p.y, p.z);
    for (p, food) in sim.crates.iter().filter(|(p, _)| area.contains(**p)) {
        tell(p, format!("{} {}", food.count(), food.item().name()));
    }
    for (p, chest) in sim.chests.iter().filter(|(p, _)| area.contains(**p)) {
        chest.items.slots().iter().flatten().for_each(|(item, count)| tell(p, format!("{count} {}", item.name())));
    }
    for (p, laid) in sim.tables.iter().filter(|(p, _)| area.contains(**p)) {
        laid.0.iter().flatten().for_each(|thing| tell(p, thing.item().name().into()));
    }
    for (p, text) in sim.signs.iter().filter(|(p, _)| area.contains(**p)) {
        tell(p, format!("a sign that says {text:?}"));
    }
    for (p, fuel) in sim.fires.iter().filter(|(p, _)| area.contains(**p)) {
        tell(p, format!("a fire that burns for {fuel:.0} more seconds"));
    }
    for drop in sim.entities.drops.iter().filter(|d| area.contains_point(d.pos)) {
        println!("lying at {}: {} {}", drop.pos, drop.count(), drop.item().name());
    }
    for sled in sim.entities.sleds.iter().filter(|s| area.contains_point(s.pos)) {
        println!("at {}: {}, with {} crates", sled.pos, sled.item().name(), sled.crates.iter().flatten().count());
    }
    for boat in sim.entities.boats.iter().filter(|b| area.contains_point(b.pos)) {
        println!("at {}: a boat of {} sections", boat.pos, boat.sections.len());
    }
    let is_tame = |a: &&taiga_sim::Animal| a.life.tame && !a.is_dead() && area.contains_point(a.pos);
    for animal in sim.entities.animals.iter().filter(is_tame) {
        println!("at {}: a tame {} {}", animal.pos, animal.kind.name(), sim.name_of(animal).unwrap_or_default());
    }
}

/// Everywhere in the world that there are blocks with this in their name, so that those of any wood are found.
fn find(sim: &Sim, part: &str) {
    let mut found: Vec<_> = sim.world.find(|b| b.name().contains(part)).into_iter().map(|(p, b)| (b, p)).collect();
    found.sort_unstable_by_key(|(block, p)| (block.name(), p.to_array()));
    println!("{} blocks with {part:?} in their name", found.len());
    for of_kind in found.chunk_by(|a, b| a.0 == b.0) {
        println!("{} {}", of_kind.len(), of_kind[0].0.name());
        of_kind.iter().take(MOST_TOLD).for_each(|(_, p)| println!("  at {},{},{}", p.x, p.y, p.z));
        if of_kind.len() > MOST_TOLD {
            println!("  and more");
        }
    }
}

fn export(sim: &mut Sim, area: Area, file: &Path) -> Result<(), String> {
    let text = |error: std::io::Error| format!("{}: {error}", file.display());
    let bytes = sim.export(area.0, area.1).to_bytes()?;
    let mut new = std::fs::File::create_new(file).map_err(text)?;
    std::io::Write::write_all(&mut new, &bytes).map_err(text)?;
    let size = area.1 - area.0 + 1;
    println!("exported {},{},{} blocks to {}", size.x, size.y, size.z, file.display());
    Ok(())
}

fn paste(sim: &mut Sim, origin: IVec3, paste: &Paste) -> Result<(), String> {
    let file = paste.file.display();
    let bytes = std::fs::read(&paste.file).map_err(|error| format!("{file}: {error}"))?;
    let schematic = Schematic::from_bytes(&bytes).map_err(|error| format!("{file}: {error}"))?;
    let from = origin + paste.at;
    let to = from + schematic.size(paste.turns) - 1;
    for what in sim.paste(&schematic, from, paste.turns, &paste.skip)? {
        println!("left out, as it isn't in the game any more: {what}");
    }
    println!("pasted from {},{},{} to {},{},{}", from.x, from.y, from.z, to.x, to.y, to.z);
    Ok(())
}

fn act(sim: &mut Sim, origin: &mut IVec3, me: Option<Me>, command: Command) -> Result<(), String> {
    let o = *origin;
    match command {
        Command::Origin(x, y, z) => {
            let y = y.unwrap_or_else(|| sim.world.prepare(x, z).y.round() as i32);
            *origin = IVec3::new(x, y, z);
            println!("the origin is {x},{y},{z}");
        }
        Command::OriginAtPlayer => {
            *origin = sim.entities.me.player.pos.floor().as_ivec3();
            println!("the origin is {},{},{}", origin.x, origin.y, origin.z);
        }
        Command::Fill(area, block) => area.at(o).cells().for_each(|p| put(sim, p, block)),
        Command::Walls(area, block) => area.at(o).walls().for_each(|p| put(sim, p, block)),
        Command::Replace(area, from, to) => {
            sim.world.prepare_all(area.at(o).0, area.at(o).1);
            let found: Vec<_> = area.at(o).cells().filter(|&p| sim.world.at(p) == Some(from)).collect();
            found.iter().for_each(|&p| put(sim, p, to));
            println!("replaced {} {}", found.len(), from.name());
        }
        Command::Copy(area, to) => {
            let from = area.at(o);
            let all = sim.export(from.0, from.1);
            sim.paste(&all, o + to, 0, &[])?;
        }
        Command::ClearTrees(x, z, radius) => sim.clear_trees(o.x + x, o.z + z, radius),
        Command::Bed(foot, way) => {
            let name = |half: &str| if way == 0 { half.to_string() } else { format!("{half} to the {}", WAYS[way]) };
            let head = foot + [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X][way];
            put(sim, o + foot, block(&name("bed"))?);
            put(sim, o + head, block(&name("head of a bed"))?);
        }
        Command::Door(p) => {
            put(sim, o + p, Block::Door);
            put(sim, o + p + IVec3::Y, Block::DoorTop);
        }
        Command::Fire(p, hours) => {
            put(sim, o + p, Block::LitCampfire);
            sim.fires.insert(o + p, hours * (DAY / 24.0) as f32);
        }
        Command::Chest(kind, p, items) => {
            let mut chest = Chest::default();
            items.into_iter().try_for_each(|(count, item)| add(&mut chest.items, item, count))?;
            let weight = chest.items.weight();
            if weight > kind.capacity() {
                return Err(format!("that weighs {weight:.1}, and a {} holds {}", kind.name(), kind.capacity()));
            }
            put(sim, o + p, kind);
            sim.chests.insert(o + p, chest);
        }
        Command::Store(p, count, item) => store(sim, o + p, count, item),
        Command::Ground([x0, z0, x1, z1]) => print_ground(sim, [o.x + x0, o.z + z0, o.x + x1, o.z + z1]),
        Command::Write(p, text) => {
            sim.world.prepare(o.x + p.x, o.z + p.z);
            if !sim.world.at(o + p).is_some_and(Block::is_sign) {
                return Err("there's no sign there".into());
            }
            sim.signs.insert(o + p, text);
        }
        Command::Player(at, look) => {
            let pos = o.as_vec3() + at;
            let cell = pos.floor().as_ivec3();
            sim.world.prepare(cell.x, cell.z);
            let (yaw, pitch) = look
                .map_or((sim.entities.me.player.yaw, sim.entities.me.player.pitch), |(yaw, pitch)| {
                    (yaw.to_radians(), pitch.to_radians())
                });
            let health = sim.entities.me.player.health;
            sim.entities.me.player = Player::at(pos);
            sim.entities.me.player.health = health;
            (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (yaw, pitch);
        }
        Command::Give(count, item) => add(&mut sim.entities.me.inventory, item, count)?,
        Command::Wear(item) => {
            let slot = taiga_sim::worn_in(item).ok_or_else(|| format!("{} can't be worn", item.name()))?;
            add(&mut sim.entities.me.inventory, item, 1)?;
            let from = sim
                .entities
                .me
                .inventory
                .slots()
                .iter()
                .position(|s| s.is_some_and(|s| s.0 == item))
                .expect("it was added");
            sim.entities.me.inventory.swap(from, slot);
        }
        Command::Empty => sim.entities.me.inventory = Inventory::default(),
        Command::Heal => sim.heal(),
        // Only ever ahead.
        Command::Hour(hour) => sim.time += DAY * (hour / 24.0 - sim.time / DAY).rem_euclid(1.0),
        Command::Cheats(are_on) => sim.rules.cheats = are_on,
        Command::Wait(seconds) => pass(sim, seconds),
        Command::Show(area) => show(sim, area.at(o)),
        Command::List(area) => list(sim, area.at(o)),
        Command::Find(part) => find(sim, &part),
        Command::Who => {
            let (year, day) = year_and_day(sim.day());
            println!("seed {}, year {year}, day {day}, {:.1} o'clock", sim.world.land.origin(), sim.hour());
            tell_player(sim.entities.me.id, sim.entities.me.player.pos, &sim.entities.me.inventory);
        }
        Command::Players => sim.known().for_each(|(id, pos, inventory)| tell_player(id, pos, inventory)),
        Command::Export(area, file) => export(sim, area.at(o), &file)?,
        Command::Paste(what) => paste(sim, o, &what)?,
        Command::BringPlayer(id, file, at, look) => {
            let mut from = open(&file.to_string_lossy())?;
            let id = claimed(&mut from, me, id);
            let look = look.map(|(yaw, pitch)| (yaw.to_radians(), pitch.to_radians()));
            sim.bring_player(&from, id, o.as_vec3() + at, look)?;
        }
        Command::OwnBed(id, p) => sim.give_bed(me.map_or(id, |me| me.now(id)), o + p)?,
        Command::Tame { at, kind, young, name } => {
            let p = o + at;
            sim.world.prepare(p.x, p.z);
            let i = sim.add_tame(kind, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5), young);
            if !name.is_empty() {
                sim.give_name(i, &name);
            }
        }
        Command::Wild(kind) => {
            let [before, now] = sim.fill_up(kind).ok_or("those aren't counted")?;
            println!("{} on land that isn't loaded: {before:.0} before, {now:.0} now", kind.name());
        }
        Command::Date(year, day, hour) => {
            let mut save = sim.save();
            save.set_time(time_of(year, day, hour.unwrap_or(sim.hour().into())));
            *sim = Sim::load(&save, LOAD_RADIUS)?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Options {
    save: Option<PathBuf>,
    origin: Option<Origin>,
    out: Option<PathBuf>,
    player: Option<PlayerId>,
    script: PathBuf,
}

impl Options {
    fn parse(args: &[String]) -> Option<Self> {
        let path = |s: &String| std::path::absolute(s).ok();
        let mut options = Self::default();
        for arg in args.chunks(2) {
            let [name, value] = arg else { return None };
            match name.as_str() {
                "--save" => options.save = Some(path(value)?),
                "--seed" => options.origin = Some(value.parse().ok()?),
                "--out" => options.out = Some(path(value)?),
                "--player" => options.player = Some(value.parse().ok()?),
                "--script" => options.script = path(value)?,
                _ => return None,
            }
        }
        (options.save.is_some() != options.origin.is_some() && options.script.file_name().is_some()).then_some(options)
    }
}

/// Load a save.
pub fn open(save: &str) -> Result<Sim, String> {
    worlds::read(Path::new(save), LOAD_RADIUS).map_err(|error| format!("{save}: {error}"))
}

/// Save a world to a new file.
pub fn write(sim: &mut Sim, file: &str) {
    let path = Path::new(file);
    assert!(!path.exists(), "{file} already exists");
    worlds::Saver::new(path.into(), None).finish(sim).expect("couldn't save the world");
}

/// Returns `None` if the arguments don't make sense.
pub fn run(args: &[String]) -> Option<Result<(), String>> {
    Options::parse(args).map(|options| edit(&options))
}

/// Have what whoever plays on this computer had in a world before there were keys be theirs, as when they join it. Returns
/// what the player who's asked for is known by then, as it may be them, by their old number.
fn claimed(from: &mut Sim, me: Option<Me>, id: PlayerId) -> PlayerId {
    let Some(me) = me else { return id };
    from.claim(me);
    me.now(id)
}

/// Whoever is in a new world has no id yet. They're the one who plays, or they'd be gone once someone joins.
fn name_player(sim: &mut Sim, player: PlayerId) {
    if sim.entities.me.id == taiga_sim::UNNAMED && sim.known().all(|(id, ..)| id != player) {
        sim.entities.me.id = player;
    }
}

fn edit(options: &Options) -> Result<(), String> {
    if let Some(out) = &options.out {
        if out.extension().is_none_or(|e| e != taiga_sim::worlds::EXTENSION) {
            return Err(format!("{} has to end in .taiga", out.display()));
        }
        if out.exists() {
            return Err(format!("{} already exists", out.display()));
        }
    }
    let script = options.script.display();
    let commands = std::fs::read_to_string(&options.script).map_err(|error| format!("{script}: {error}"))?;
    let commands = parse(&commands).map_err(|error| format!("{script}:\n{error}"))?;
    let mut sim = match (&options.save, options.origin) {
        (Some(save), _) => open(&save.to_string_lossy())?,
        (None, origin) => Sim::new(origin.expect("it was checked"), LOAD_RADIUS),
    };
    let (player, me) = match options.player {
        Some(player) => (player, None),
        None => {
            // Whoever plays on this computer, or they'd come to the world as someone new, with nothing.
            kept::go_there();
            let identity = Identity::load();
            identity.save().map_err(|error| format!("couldn't save who you are: {error}"))?;
            sim.claim(identity.me());
            (identity.key.id(), Some(identity.me()))
        }
    };
    name_player(&mut sim, player);
    sim.start_as(player);
    let mut origin = IVec3::ZERO;
    for (n, command) in commands {
        act(&mut sim, &mut origin, me, command).map_err(|error| format!("{script}, line {n}: {error}"))?;
    }
    if let Some(out) = &options.out {
        Rules::write(&sim.rules, out)?;
        write(&mut sim, &out.to_string_lossy());
        println!("wrote {}", out.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(s: &str) -> Command {
        Command::parse(s).unwrap().unwrap()
    }

    #[test]
    fn lines_say_what_to_do() {
        let area = Area(IVec3::new(-1, 0, 2), IVec3::new(3, 4, 5));
        assert_eq!(line("fill 3,0,5 -1,4,2 stone bricks # a floor"), Command::Fill(area, Block::StoneBricks));
        assert_eq!(line("replace -1,0,2 3,4,5 snow -> air"), Command::Replace(area, Block::Snow, Block::Air));
        assert_eq!(line("give 12 arrow"), Command::Give(12, Item::Arrow));
        assert_eq!(line("give bow"), Command::Give(1, Item::Bow));
        assert_eq!(line("store 1,2,3 4 coal"), Command::Store(IVec3::new(1, 2, 3), 4, Item::Coal));
        assert_eq!(line("origin 5,-6"), Command::Origin(5, None, -6));
        assert_eq!(line("bed 1,2,3 west"), Command::Bed(IVec3::new(1, 2, 3), 3));
        let items = vec![(2, Item::Coal), (1, Item::Bow)];
        assert_eq!(line("chest 0,0,0 2 coal, bow"), Command::Chest(Block::Chest, IVec3::ZERO, items));
        assert_eq!(line("stone-chest 0,0,0"), Command::Chest(Block::StoneChest, IVec3::ZERO, vec![]));
        assert_eq!(line("write 1,2,3 To the | lake #2"), Command::Write(IVec3::new(1, 2, 3), "To the\nlake #2".into()));
        let skip = vec![Block::Air, Block::Snow];
        let paste = Paste { at: IVec3::new(1, -1, 2), file: path("hut").unwrap().0, turns: 3, skip };
        assert_eq!(line("paste 1,-1,2 hut turns 3 skip air, snow"), Command::Paste(paste.clone()));
        let whole = Paste { turns: 0, skip: vec![], ..paste };
        assert_eq!(line("paste 1,-1,2 hut"), Command::Paste(whole));
        let bring =
            Command::BringPlayer(PlayerId(0x1f), path("\"World 1.taiga\"").unwrap().0, Vec3::new(0.5, 1.0, 2.0), None);
        assert_eq!(line("bring-player 000000000000001f \"World 1.taiga\" 0.5,1,2"), bring);
        assert_eq!(line("date 1,20 8.5"), Command::Date(1, 20, Some(8.5)));
        let at = IVec3::new(1, 0, -2);
        let dolly = Command::Tame { at, kind: Kind::Sheep, young: false, name: "Dolly".into() };
        assert_eq!(line("tame 1,0,-2 sheep Dolly"), dolly);
        let young = Command::Tame { at, kind: Kind::Deer, young: true, name: String::new() };
        assert_eq!(line("tame 1,0,-2 young deer # a fawn"), young);
        assert!(Command::parse("tame 1,0,-2 bear").is_err(), "bears don't get tame");
        assert_eq!(line("wild great tit # as many as in a new world"), Command::Wild(Kind::GreatTit));
        assert!(Command::parse("wild ice dragon").is_err(), "those come with their lairs");
        assert_eq!(Command::parse("  # nothing"), Ok(None));
        for wrong in ["write 0,0,0 a | b | c | d | e", "write 0,0,0 Привет"] {
            assert!(Command::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn files_with_spaces_are_in_quotes() {
        let (file, rest) = path("\"World 1.taiga\" 4,1,4").unwrap();
        assert_eq!((file.file_name().unwrap().to_str(), rest), (Some("World 1.taiga"), "4,1,4"));
        for wrong in ["export 0,0,0 1,1,1 my hut", "export 0,0,0 1,1,1", "paste 0,0,0 \"my hut"] {
            assert!(Command::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn whoever_is_in_an_old_save_is_the_one_who_plays() {
        let mut sim = taiga_sim::made::sim(1, 1);
        sim.entities.me.inventory.add(Item::Hatchet, 1);
        name_player(&mut sim, PlayerId(5));
        sim.start_as(PlayerId(5));
        assert_eq!((sim.entities.me.id, sim.entities.me.inventory.count(Item::Hatchet)), (PlayerId(5), 1));
        name_player(&mut sim, PlayerId(6));
        assert_eq!(sim.entities.me.id, PlayerId(5), "they have a name");
    }

    #[test]
    fn whoever_plays_is_known_in_a_world_from_before_keys() {
        let me = Me { id: taiga_sim::Key::from_secret([1; 32]).id(), was: PlayerId(7) };
        let mut from = taiga_sim::made::sim(1, 1);
        from.start_as(me.was);
        // Either by their ID, or by the number they had.
        assert_eq!([me.id, me.was].map(|asked| claimed(&mut from, Some(me), asked)), [me.id; 2]);
        assert_eq!(from.entities.me.id, me.id);
        // Someone else is who they are.
        assert_eq!(claimed(&mut from, Some(me), PlayerId(8)), PlayerId(8));
    }

    #[test]
    fn all_that_is_wrong_is_told_with_its_line() {
        let wrong = "heal\nfill 1,2,3 4,5,6 cheese\n\nfly\nhour 25\ndate 0,99\npaste 0,0,0 hut turns 4\nfill 0,0,0 9999,200,9999 stone";
        let error = parse(wrong).unwrap_err();
        let lines: Vec<_> = error.lines().map(|l| l.split(':').next().unwrap()).collect();
        assert_eq!(lines, ["line 2", "line 4", "line 5", "line 6", "line 7", "line 8"], "{error}");
    }

    #[test]
    fn walls_have_no_floor_or_middle() {
        let area = Area::new(IVec3::ZERO, IVec3::new(3, 1, 3)).unwrap();
        assert_eq!((area.cells().count(), area.walls().count()), (32, 24));
    }

    #[test]
    fn a_tame_animal_is_put_there_with_its_name() {
        let mut sim = taiga_sim::made::sim(1, 1);
        sim.entities.animals.clear();
        let mut origin = IVec3::ZERO;
        for command in ["tame 1,80,2 sheep Dolly", "tame 3,80,2 young deer"] {
            act(&mut sim, &mut origin, None, line(command)).unwrap();
        }
        let [sheep, deer] = &sim.entities.animals[..] else { panic!("there are two") };
        assert!(sheep.life.tame && !sheep.is_young() && deer.life.tame && deer.is_young());
        assert_eq!((sim.name_of(sheep), sim.name_of(deer)), (Some("Dolly"), None));
        assert_eq!(sheep.pos.floor().as_ivec3(), IVec3::new(1, 80, 2));
    }

    #[test]
    fn what_doesnt_fit_is_refused() {
        let mut chest = Chest::default().items;
        assert!(add(&mut chest, Item::Coal, 500).is_ok());
        assert!(add(&mut chest, Item::Bow, 40).is_err(), "bows don't stack");
    }
}
