mod animals;
mod app;
mod audio;
mod bees;
mod bench;
mod boats;
mod book;
mod bow;
mod chat;
mod clicks;
mod climbing;
mod cogs;
mod cold;
mod command;
mod controls;
mod cover;
mod crates;
mod debug;
mod depths;
mod donut;
mod dragons;
mod drops;
mod echo;
mod ecology;
mod edit;
mod engines;
mod falling;
mod far;
mod feats;
mod figure;
mod fishing;
mod flames;
#[cfg(test)]
mod flicker;
mod flow;
mod friends;
mod globe;
mod gpu_times;
mod graphics;
mod hand;
mod held;
mod hud;
mod keys;
mod laps;
mod light;
mod locomotive;
mod looks;
mod map;
mod menu;
mod mesh;
mod mixer;
mod models;
mod needs;
mod pace;
mod perspective;
mod picture;
mod precipitation;
mod render;
mod rooms;
mod roster;
mod scenes;
mod scout;
mod screenshot;
mod servers;
mod settings;
mod shader;
mod shelter;
mod shield;
mod sight;
mod signs;
mod skeletons;
mod sky;
mod sleds;
mod smoke;
mod sounds;
mod spear;
mod spiders;
mod staging;
mod stress;
mod textures;
mod thermal;
mod trial;
mod turning;
mod walker;
mod workers;

use taiga_say::say;

const SEED: u32 = 1;

const USAGE: &str = "\
usage: taiga
       taiga play FILE.taiga
       (opens that world right away)
       taiga --screenshot FILE.png [--at X,Z] [--look YAW,PITCH] [--save FILE] [--eye X,Y,Z] [--hour HOUR] [--snow LAYERS] [--grass HOURS] [--dig PROGRESS] [--walk SECONDS] [--warmth WARMTH] [--asleep SECONDS] [--out-for SECONDS] [--carry ITEM,...] [--wear ITEM,...] [--view-distance BLOCKS] [--field-of-view DEGREES] [--low-graphics true] [--perspective behind|facing] [--time FRAMES] [--frames COUNT,SPEED] [--unnoticed true] [--missed-card USED,FASTER] [--hud play|inventory|map|feats|stats|only-stats|naming|writing|command|ops|teleport|spawn|chat|said|pause|menu|character|new|hardcore|cheats|named|taken|crashed|release|servers|join|copied|unlisted|version|full|players|starting|loading|opening|opens|returning|kicked|out|called|password|wrong|open|settings|controls] [--group GROUP] [--search TEXT] [--how ITEM] [--only-makeable true] [--cursor X,Y] [--map-at X,Z] [--map-torus YAW,PITCH,DISTANCE] [--zoom-out STEPS] [--waypoints X,Z,SIGN,NAME;...] [--edit-waypoint INDEX] [--friends-waypoints X,Z,SIGN,NAME;...] [--public-waypoints COUNT] [--hide-waypoints yours|others] [--size WIDTH,HEIGHT] [--animals KIND,X[@Y],Z,YAW[,HEALTH,SECONDS_SINCE_HIT];...] [--animals-named NAME,...] [--animals-owned FRIEND] [--animals-saddled true] [--animals-ridden player|friends] [--friends X[@Y],Z,YAW,PITCH,stand|walk|jump|crouch|creep|dig|use[,ITEM...];...] [--characters NAME[,SKIN,HAIR,HAIR COLOR,BEARD,SHIRT,TROUSERS];...] [--friends-cast SECONDS] [--boats X,Z,YAW,wood|hide,LAYOUT;...] [--last-put BLOCK,X,Y,Z,X,Y,Z;...|@FILE] [--last-wait SECONDS] [--moment HOUR] [--weather clear|cloudy|overcast|drizzle|rain|light snow|snow|storm|blizzard] [--conjure WEATHER] [--ground X,Z,X,Z] [--write FILE] [--globe-far DISTANCE]
       (draws one frame without a window; look is in degrees, and progress from 0 to 1)
       taiga --sounds FOLDER [NAME]
       (writes every sound to a file)
       taiga world FILE.png [SEED] [HOUR]
       (draws a map of the whole world)
       taiga weather FILE.png [SEED] [HOUR]
       (draws the weather of the whole world: clouds, rain in blue, snow in white, storms in red, and arrows that go with the wind)
       taiga heights FILE.png [SEED]
       (draws how high the ground is in the whole world, without water)
       taiga ways FILE.png [SEED]
       (draws where animals can walk in the whole world: each land that's cut off by water has a color)
       taiga regions FOLDER [SEED] [YEARS]
       (runs the animals of a whole new world for some years, or 3, and writes tables of them)
       taiga geothermal FILE.png [SEED]
       (draws how much heat there is under the whole world)
       taiga bench [--low-graphics true] [--view-distance BLOCKS] [--size WIDTH,HEIGHT] [--frame-rate FRAMES] [--seconds SECONDS] [--warm-up SECONDS] [--seed SEED] [--save FILE] [--hour HOUR] [--storm true] [--walk false] [--known true] [--fly BLOCKS] [--join ADDRESS] [--key FILE]
       (plays by itself without a window, and tells whether it's 60 frames per second, or as many as --frame-rate says; with --fly, it flies straight on as a spectator, so many blocks per second, and tells how much of the land was there; with --join, it plays on that server in a window, as whose key is in that file)
       taiga heat
       (prints a report on how heat behaves)
       taiga ecology FILE.svg
       (prints what every animal eats and how it has young, and draws what eats what, which takes Graphviz)";

/// One of the arguments, if it's there.
fn number<T: std::str::FromStr>(args: &[String], i: usize, or: T) -> T {
    args.get(i).and_then(|s| s.parse().ok()).unwrap_or(or)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        app::run(None);
        return;
    }
    if let [command, file] = &args[..]
        && command == "play"
    {
        app::run(Some(file.as_ref()));
        return;
    }
    if let [option, folder, named @ ..] = &args[..]
        && option == "--sounds"
    {
        audio::write_all(folder, named.first().map_or("", |name| name)).expect("couldn't write the sounds");
        return;
    }
    if args == ["heat"] {
        print!("{}", taiga_sim::heat::report::report());
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "world"
    {
        let origin = number(rest, 0, SEED.into());
        let hour = number(rest, 1, 10.0);
        screenshot::take_world(file, origin, hour);
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "weather"
    {
        let origin = number(rest, 0, SEED.into());
        let hour = number(rest, 1, 10.0);
        screenshot::take_weather(file, origin, hour);
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "heights"
    {
        let origin = number(rest, 0, SEED.into());
        screenshot::take_heights(file, origin);
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "ways"
    {
        let origin = number(rest, 0, SEED.into());
        screenshot::take_ways(file, origin);
        return;
    }
    if let [command, folder, rest @ ..] = &args[..]
        && command == "regions"
    {
        let (origin, years) = (number(rest, 0, SEED.into()), number(rest, 1, 3));
        taiga_sim::regions::record::record(folder.as_ref(), origin, years, rest.iter().any(|a| a == "trials"))
            .expect("the tables can be written");
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "geothermal"
    {
        let origin = number(rest, 0, SEED.into());
        screenshot::take_geothermal(file, origin);
        return;
    }
    if let [command, file] = &args[..]
        && command == "ecology"
    {
        print!("{}", taiga_sim::species::report::table());
        if let Err(error) = ecology::draw(file) {
            say!("couldn't draw {file}: {error}");
            std::process::exit(1);
        }
        return;
    }
    if args[0] == "bench"
        && let Some(options) = bench::Options::parse(&args[1..])
    {
        bench::run(&options);
        return;
    }
    if args[0] == "edit"
        && let Some(result) = edit::run(&args[1..])
    {
        if let Err(error) = result {
            say!("{error}");
            std::process::exit(1);
        }
        return;
    }
    if args == ["scenes"] {
        picture::list();
        return;
    }
    if args[0] == "picture"
        && let Some(options) = picture::Options::parse(&args[1..])
    {
        if let Err(error) = picture::take(&options) {
            say!("{error}");
            std::process::exit(1);
        }
        return;
    }
    if args[0] == "donut"
        && let Some(options) = donut::Options::parse(&args[1..])
    {
        donut::run(&options);
        return;
    }
    if scout::run(&args) || depths::run(&args) {
        return;
    }
    match screenshot::Options::parse(&args) {
        Some(mut options) => screenshot::take(&mut options),
        None => {
            let more = [picture::USAGE, donut::USAGE, scout::USAGE, edit::USAGE, depths::USAGE].join("\n       ");
            say!("{USAGE}\n       {more}");
            std::process::exit(2);
        }
    }
}
