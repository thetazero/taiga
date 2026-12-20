//! Commands to build things in a world, and to equip its player, from a script. See `docs/editing-worlds.md`.

use crate::house;
use crate::screenshot;
use crate::settings::Identity;
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use std::path::PathBuf;
use taiga_sim::{Block, Chest, DAY, Inventory, Item, LOAD_RADIUS, Player, PlayerId, Rules, Sim, Vitals, kept};

pub const USAGE: &str = "\
       taiga edit (--save FILE | --seed SEED) [--out FILE] [--player ID] --script FILE
       (builds things in a world and equips its player, as a script says: see docs/editing-worlds.md)";

/// More than this at once is likely a typo.
const MOST: i64 = 2_000_000;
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
    Who,
}

fn numbers<T: std::str::FromStr, const N: usize>(s: &str) -> Result<[T; N], String> {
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
        let line = line.split('#').next().unwrap_or_default().trim();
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
            "player" => {
                let (at, look) = word(rest);
                let look = (!look.is_empty()).then(|| numbers::<f32, 2>(look)).transpose()?;
                Self::Player(numbers::<f32, 3>(at)?.into(), look.map(|[yaw, pitch]| (yaw, pitch)))
            }
            "give" => some(rest).map(|(count, item)| Self::Give(count, item))?,
            "wear" => Self::Wear(item(rest)?),
            "empty" => Self::Empty,
            "heal" => Self::Heal,
            "hour" => Self::Hour(rest.parse().ok().filter(|h| (0.0..24.0).contains(h)).ok_or("hour takes 0 to 24")?),
            "cheats" => match rest {
                "on" => Self::Cheats(true),
                "off" => Self::Cheats(false),
                _ => return Err("cheats are on or off".into()),
            },
            "wait" => Self::Wait(rest.parse().map_err(|_| "wait takes seconds")?),
            "show" => Self::Show(area(rest)?.0),
            "who" => Self::Who,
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

/// Load what's there, so that it can be told.
fn load(sim: &mut Sim, Area(a, b): Area) {
    for x in (a.x..=b.x).step_by(16).chain([b.x]) {
        for z in (a.z..=b.z).step_by(16).chain([b.z]) {
            sim.world.prepare(x, z);
        }
    }
}

/// Put a block there, with what it needs to work. What was in the one before is gone.
fn put(sim: &mut Sim, p: IVec3, block: Block) {
    sim.fires.remove(&p);
    sim.torches.remove(&p);
    sim.chests.remove(&p);
    sim.crates.remove(&p);
    sim.tables.remove(&p);
    screenshot::put(sim, &[(block, p, p)]);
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
    load(sim, area);
    let Area(a, b) = area;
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

fn who(sim: &Sim) {
    println!("player {:016x} at {}, with {:.1} in all:", sim.id.0, sim.player.pos, sim.inventory.weight());
    for (item, count) in sim.inventory.slots().iter().flatten() {
        println!("  {count} {}{}", item.name(), if sim.inventory.wears(*item) { ", worn" } else { "" });
    }
}

fn act(sim: &mut Sim, origin: &mut IVec3, command: Command) -> Result<(), String> {
    let o = *origin;
    match command {
        Command::Origin(x, y, z) => {
            let y = y.unwrap_or_else(|| sim.world.prepare(x, z).y.round() as i32);
            *origin = IVec3::new(x, y, z);
            println!("the origin is {x},{y},{z}");
        }
        Command::OriginAtPlayer => {
            *origin = sim.player.pos.floor().as_ivec3();
            println!("the origin is {},{},{}", origin.x, origin.y, origin.z);
        }
        Command::Fill(area, block) => area.at(o).cells().for_each(|p| put(sim, p, block)),
        Command::Walls(area, block) => area.at(o).walls().for_each(|p| put(sim, p, block)),
        Command::Replace(area, from, to) => {
            load(sim, area.at(o));
            let found: Vec<_> = area.at(o).cells().filter(|&p| sim.world.at(p) == Some(from)).collect();
            found.iter().for_each(|&p| put(sim, p, to));
            println!("replaced {} {}", found.len(), from.name());
        }
        Command::Copy(area, to) => {
            let from = area.at(o);
            load(sim, from);
            let blocks: Vec<_> = from.cells().map(|p| (p - from.0, sim.world.at(p))).collect();
            for (d, block) in blocks {
                put(sim, o + to + d, block.unwrap_or(Block::Air));
            }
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
        Command::Player(at, look) => {
            let pos = o.as_vec3() + at;
            let cell = pos.floor().as_ivec3();
            sim.world.prepare(cell.x, cell.z);
            let (yaw, pitch) =
                look.map_or((sim.player.yaw, sim.player.pitch), |(yaw, pitch)| (yaw.to_radians(), pitch.to_radians()));
            sim.player = Player::at(pos);
            (sim.player.yaw, sim.player.pitch) = (yaw, pitch);
        }
        Command::Give(count, item) => add(&mut sim.inventory, item, count)?,
        Command::Wear(item) => {
            let slot = item.worn_in().ok_or_else(|| format!("{} can't be worn", item.name()))?;
            add(&mut sim.inventory, item, 1)?;
            let from = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == item)).expect("it was added");
            sim.inventory.swap(from, slot);
        }
        Command::Empty => sim.inventory = Inventory::default(),
        Command::Heal => sim.vitals = Vitals::default(),
        // Only ever ahead.
        Command::Hour(hour) => sim.time += DAY * (hour / 24.0 - sim.time / DAY).rem_euclid(1.0),
        Command::Cheats(are_on) => sim.rules.cheats = are_on,
        Command::Wait(seconds) => screenshot::pass(sim, seconds),
        Command::Show(area) => show(sim, area.at(o)),
        Command::Who => who(sim),
    }
    Ok(())
}

#[derive(Default)]
struct Options {
    save: Option<PathBuf>,
    seed: Option<u32>,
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
                "--seed" => options.seed = Some(value.parse().ok()?),
                "--out" => options.out = Some(path(value)?),
                "--player" => options.player = Some(PlayerId(u64::from_str_radix(value, 16).ok()?)),
                "--script" => options.script = path(value)?,
                _ => return None,
            }
        }
        (options.save.is_some() != options.seed.is_some() && options.script.file_name().is_some()).then_some(options)
    }
}

/// Returns `None` if the arguments don't make sense.
pub fn run(args: &[String]) -> Option<Result<(), String>> {
    Options::parse(args).map(|options| edit(&options))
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
    let mut sim = match (&options.save, options.seed) {
        (Some(save), _) => house::open(&save.to_string_lossy(), None)?.0,
        (None, seed) => Sim::new(seed.expect("it was checked"), LOAD_RADIUS),
    };
    let player = match options.player {
        Some(player) => player,
        None => {
            // Whoever plays on this computer, or they'd come to the world as someone new, with nothing.
            let identity = Identity::load(&kept::go_there());
            identity.save().map_err(|error| format!("couldn't save who you are: {error}"))?;
            identity.player
        }
    };
    sim.start_as(player);
    let mut origin = IVec3::ZERO;
    for (n, command) in commands {
        act(&mut sim, &mut origin, command).map_err(|error| format!("{script}, line {n}: {error}"))?;
    }
    if let Some(out) = &options.out {
        Rules::write(&sim.rules, out)?;
        house::write(&mut sim, &out.to_string_lossy());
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
        assert_eq!(line("origin 5,-6"), Command::Origin(5, None, -6));
        assert_eq!(line("bed 1,2,3 west"), Command::Bed(IVec3::new(1, 2, 3), 3));
        let items = vec![(2, Item::Coal), (1, Item::Bow)];
        assert_eq!(line("chest 0,0,0 2 coal, bow"), Command::Chest(Block::Chest, IVec3::ZERO, items));
        assert_eq!(line("stone-chest 0,0,0"), Command::Chest(Block::StoneChest, IVec3::ZERO, vec![]));
        assert_eq!(Command::parse("  # nothing"), Ok(None));
    }

    #[test]
    fn all_that_is_wrong_is_told_with_its_line() {
        let wrong = "heal\nfill 1,2,3 4,5,6 cheese\n\nfly\nhour 25\nfill 0,0,0 9999,200,9999 stone";
        let error = parse(wrong).unwrap_err();
        let lines: Vec<_> = error.lines().map(|l| l.split(':').next().unwrap()).collect();
        assert_eq!(lines, ["line 2", "line 4", "line 5", "line 6"], "{error}");
    }

    #[test]
    fn walls_have_no_floor_or_middle() {
        let area = Area::new(IVec3::ZERO, IVec3::new(3, 1, 3)).unwrap();
        assert_eq!((area.cells().count(), area.walls().count()), (32, 24));
    }

    #[test]
    fn what_doesnt_fit_is_refused() {
        let mut chest = Chest::default().items;
        assert!(add(&mut chest, Item::Coal, 500).is_ok());
        assert!(add(&mut chest, Item::Bow, 40).is_err(), "bows don't stack");
    }
}
