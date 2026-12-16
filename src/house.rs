//! Commands to move a house from one world to another. See `docs/moving-houses.md`.

use std::path::Path;
use std::sync::Arc;
use taiga_sim::climate::year_and_day;
use taiga_sim::worlds;
use taiga_sim::{House, LOAD_RADIUS, Land, Sim};

pub const USAGE: &str = "\
       taiga house look --save FILE [--land FILE]
       taiga house find --save FILE [--land FILE] --from X,Z,X,Z [--seed SEED | --into FILE] [--near X,Z] [--radius BLOCKS]
       taiga house move --save FILE [--land FILE] --from X,Z,X,Z [--seed SEED | --into FILE] --at X,Z [--turns 0-3] [--up BLOCKS] --out FILE
       (moves a house to another world: see docs/moving-houses.md)";

/// Anything that's made of fewer blocks than this isn't a house.
const SMALL: u32 = 6;

#[derive(Default)]
struct Options {
    save: String,
    land: Option<String>,
    from: Option<[i32; 4]>,
    seed: Option<u32>,
    into: Option<String>,
    near: Option<(i32, i32)>,
    radius: Option<i32>,
    at: Option<(i32, i32)>,
    turns: u8,
    up: Option<i32>,
    out: Option<String>,
}

impl Options {
    fn parse(args: &[String]) -> Option<Self> {
        let numbers = |s: &str| s.split(',').map(|n| n.trim().parse().ok()).collect::<Option<Vec<i32>>>();
        let pair = |s: &str| match numbers(s)?[..] {
            [x, z] => Some((x, z)),
            _ => None,
        };
        let mut options = Self::default();
        for arg in args.chunks(2) {
            let [name, value] = arg else { return None };
            match name.as_str() {
                "--save" => options.save = value.clone(),
                "--land" => options.land = Some(value.clone()),
                "--from" => options.from = Some(numbers(value)?.try_into().ok()?),
                "--seed" => options.seed = Some(value.parse().ok()?),
                "--into" => options.into = Some(value.clone()),
                "--near" => options.near = Some(pair(value)?),
                "--radius" => options.radius = Some(value.parse().ok()?),
                "--at" => options.at = Some(pair(value)?),
                "--turns" => options.turns = value.parse().ok().filter(|t| *t < 4)?,
                "--up" => options.up = Some(value.parse().ok()?),
                "--out" => options.out = Some(value.clone()),
                _ => return None,
            }
        }
        (!options.save.is_empty() && (options.seed.is_none() || options.into.is_none())).then_some(options)
    }
}

/// Load a save, on the land of the version of the game that it's from.
pub fn open(save: &str, land: Option<&str>) -> Result<Sim, String> {
    let read = |file: &str| std::fs::read_to_string(file).map_err(|error| format!("{file}: {error}"));
    let land = match land {
        Some(file) => {
            let land = Land::parse(&read(file)?).ok_or_else(|| format!("{file} isn't land"))?;
            if !land.unknown.is_empty() {
                eprintln!("the land has blocks that are no longer in the game, shown as dirt: {:?}", land.unknown);
            }
            Some(Arc::new(land))
        }
        None => None,
    };
    worlds::read(Path::new(save), land, LOAD_RADIUS)
}

/// Save a world to a new file.
pub fn write(sim: &mut Sim, file: &str) {
    let path = Path::new(file);
    assert!(!path.exists(), "{file} already exists");
    worlds::Saver::new(path.into(), None).finish(sim).expect("couldn't save the world");
}

/// Returns `None` if the arguments don't make sense.
pub fn run(args: &[String]) -> Option<Result<(), String>> {
    let (command, rest) = args.split_first()?;
    let options = Options::parse(rest)?;
    match command.as_str() {
        "look" => Some(look(&options)),
        "find" if options.from.is_some() => Some(find(&options)),
        "move" if options.from.is_some() && options.at.is_some() && options.out.is_some() => Some(move_it(&options)),
        _ => None,
    }
}

fn look(options: &Options) -> Result<(), String> {
    let sim = open(&options.save, options.land.as_deref())?;
    let (year, day) = year_and_day(sim.day());
    println!("seed {}, year {year}, day {day}, {:.1} o'clock, {:?}", sim.world.seed(), sim.hour(), sim.season());
    match sim.fits_land() {
        Some(fits) if fits < 0.95 => {
            println!("only {:.0}% of what lies on something does: this is NOT the land it was played on", fits * 100.0);
        }
        Some(fits) => println!("{:.0}% of what lies on something does: the land is right, or close", fits * 100.0),
        None => println!("there's too little snow and so on to tell whether the land is right: take screenshots"),
    }
    for (id, p, inventory) in sim.known() {
        println!("player {:016x} at {:.1},{:.1},{:.1}, with:", id.0, p.x, p.y, p.z);
        for (item, count) in inventory.slots().iter().flatten() {
            println!("  {count} {}", item.name());
        }
    }
    let (places, small): (Vec<_>, Vec<_>) =
        sim.built().into_iter().partition(|b| b.blocks.values().sum::<u32>() >= SMALL);
    for place in &places {
        let (a, b) = (place.min, place.max);
        println!("built: --from {},{},{},{}, at heights {} to {}", a.x, a.z, b.x, b.z, a.y, b.y);
        let blocks: Vec<_> = place.blocks.iter().map(|(name, count)| format!("{count} {name}")).collect();
        println!("  {}", blocks.join(", "));
        for (p, food) in sim.crates.iter().filter(|(p, _)| place.contains(**p)) {
            println!("  at {},{},{}: {} {}", p.x, p.y, p.z, food.pile.count(), food.item.name());
        }
        for (p, chest) in sim.chests.iter().filter(|(p, _)| place.contains(**p)) {
            for (item, count) in chest.items.slots().iter().flatten() {
                println!("  at {},{},{}: {count} {}", p.x, p.y, p.z, item.name());
            }
        }
        for (p, laid) in sim.tables.iter().filter(|(p, _)| place.contains(**p)) {
            for thing in laid.0.iter().flatten() {
                println!("  at {},{},{}: {}", p.x, p.y, p.z, thing.item().name());
            }
        }
        for (p, fuel) in sim.fires.iter().filter(|(p, _)| place.contains(**p)) {
            println!("  at {},{},{}: a fire that burns for {fuel:.0} more seconds", p.x, p.y, p.z);
        }
    }
    for place in &small {
        let blocks: Vec<_> = place.blocks.iter().map(|(name, count)| format!("{count} {name}")).collect();
        println!("also, at {},{},{}: {}", place.min.x, place.min.y, place.min.z, blocks.join(", "));
    }
    for d in &sim.drops {
        println!("lying at {:.1},{:.1},{:.1}: {} {}", d.pos.x, d.pos.y, d.pos.z, d.batch.count, d.item.name());
    }
    Ok(())
}

/// The old world, the house in it, the world it's to be moved to if that's a save, and the seed of that.
fn prepare(options: &Options) -> Result<(Sim, House, Option<Sim>, u32), String> {
    let old = open(&options.save, options.land.as_deref())?;
    let [x0, z0, x1, z1] = options.from.expect("it was checked");
    let house = House::new(&old, (x0, z0), (x1, z1));
    if house.is_empty() {
        return Err("nothing was built there".into());
    }
    let into = options.into.as_ref().map(|file| worlds::read(Path::new(file), None, LOAD_RADIUS)).transpose()?;
    let seed = into.as_ref().map_or(options.seed.unwrap_or(old.world.seed()), |sim| sim.world.seed());
    Ok((old, house, into, seed))
}

fn find(options: &Options) -> Result<(), String> {
    let (_, house, into, seed) = prepare(options)?;
    let world = into.map_or_else(|| taiga_sim::World::new(seed, LOAD_RADIUS), |sim| sim.world);
    let (water, wooded) = house.surroundings();
    println!("around the house: {:.0}% water, {:.0}% wooded", water * 100.0, wooded * 100.0);
    println!("in the world with seed {seed}, the most like it first:");
    let near = options.near.unwrap_or(((house.min.0 + house.max.0) / 2, (house.min.1 + house.max.1) / 2));
    for s in house.find_spots(&world, near, options.radius.unwrap_or(400)) {
        let (water, wooded) = (s.water * 100.0, s.wooded * 100.0);
        println!("  --at {},{} --turns {}: cost {:.1}", s.at.0, s.at.1, s.turns, s.cost);
        println!("    ground off by {:.1}, {water:.0}% water, {wooded:.0}% wooded, on {}", s.uneven, s.top.name());
    }
    Ok(())
}

fn move_it(options: &Options) -> Result<(), String> {
    let out = Path::new(options.out.as_ref().expect("it was checked"));
    if out.extension().is_none_or(|e| e != "taiga") {
        return Err(format!("{} has to end in .taiga", out.display()));
    }
    if out.exists() {
        return Err(format!("{} already exists", out.display()));
    }
    let (mut old, house, into, seed) = prepare(options)?;
    let at = options.at.expect("it was checked");
    let spot_in = |world: &taiga_sim::World| {
        let mut spot = house.spot(world, at, options.turns);
        spot.up = options.up.unwrap_or(spot.up);
        println!("moved to {},{}, {} up", at.0, at.1, spot.up);
        spot
    };
    let left = old.drops.iter().filter(|d| !house.contains(d.pos.floor().as_ivec3())).count();
    let mut sim = match into {
        Some(mut sim) => {
            let spot = spot_in(&sim.world);
            house.move_into(&old, &mut sim, &spot);
            sim
        }
        None => {
            let spot = spot_in(&taiga_sim::World::new(seed, LOAD_RADIUS));
            let world = taiga_sim::World::new(seed, LOAD_RADIUS);
            let sim = house.move_to_new(&mut old, world, &spot);
            for (id, pos, _) in sim.known() {
                println!("player {:016x} is at {pos}", id.0);
            }
            sim
        }
    };
    if left > 0 {
        println!("{left} heaps of items lying elsewhere were left behind");
    }
    worlds::Saver::new(out.into(), None).finish(&mut sim)?;
    // That it loads is part of it having worked.
    worlds::read(out, None, LOAD_RADIUS)?;
    println!("wrote {}", out.display());
    Ok(())
}
