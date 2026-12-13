/// The system's own can have a thread wait for another that's freeing or getting memory. Those that make chunks and meshes
/// only run when there's time left, so a frame could wait for long.
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod animals;
mod app;
mod audio;
mod bees;
mod bench;
mod boats;
mod book;
mod bow;
mod clicks;
mod cold;
mod cover;
mod crates;
mod drops;
mod ecology;
mod falling;
mod far;
mod figure;
mod fishing;
mod flakes;
mod flames;
#[cfg(test)]
mod flicker;
mod flow;
mod friends;
mod globe;
mod hand;
mod house;
mod hud;
mod light;
mod map;
mod menu;
mod mesh;
mod mixer;
mod models;
mod rain;
mod render;
mod screenshot;
mod settings;
mod shelter;
mod sky;
mod sleds;
mod smoke;
mod sounds;
mod spear;
mod stress;
mod textures;
mod thermal;
mod walker;

const SEED: u32 = 1;

const USAGE: &str = "\
usage: taiga
       taiga --screenshot FILE.png [--at X,Z] [--look YAW,PITCH] [--save FILE] [--land FILE] [--eye X,Y,Z] [--hour HOUR] [--snow LAYERS] [--grass HOURS] [--dig PROGRESS] [--warmth WARMTH] [--asleep SECONDS] [--carry ITEM,...] [--wear ITEM,...] [--view-distance BLOCKS] [--field-of-view DEGREES] [--low-graphics true] [--time FRAMES] [--hud play|inventory|map|pause|menu|new|named|taken|load|join|open|settings|controls] [--group GROUP] [--search TEXT] [--only-makeable true] [--cursor X,Y] [--zoom-out STEPS] [--waypoints X,Z,SIGN,NAME;...] [--edit-waypoint INDEX] [--size WIDTH,HEIGHT] [--animals KIND,X,Z,YAW[,HEALTH,SECONDS_SINCE_HIT];...] [--friends X,Z,YAW,PITCH,stand|walk|dig|use[,ITEM...];...]
       (draws one frame without a window; look is in degrees, and progress from 0 to 1)
       taiga --sounds FOLDER
       (writes every sound to a file)
       taiga world FILE.png [SEED] [HOUR]
       (draws a map of the whole world)
       taiga heights FILE.png [SEED]
       (draws how high the ground is in the whole world, without water)
       taiga bench [--low-graphics true] [--view-distance BLOCKS] [--size WIDTH,HEIGHT] [--seconds SECONDS] [--warm-up SECONDS] [--seed SEED] [--save FILE] [--hour HOUR] [--storm true] [--walk false]
       (plays by itself without a window, and tells whether it's 60 frames per second)
       taiga heat
       (prints a report on how heat behaves)
       taiga ecology FILE.svg
       (prints what every animal eats and how it has young, and draws what eats what, which takes Graphviz)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        app::run();
        return;
    }
    if let [option, folder] = &args[..]
        && option == "--sounds"
    {
        audio::write_all(folder).expect("couldn't write the sounds");
        return;
    }
    if args == ["heat"] {
        print!("{}", taiga_sim::heat::report::report());
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "world"
    {
        let seed = rest.first().and_then(|s| s.parse().ok()).unwrap_or(SEED);
        let hour = rest.get(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
        screenshot::take_world(file, seed, hour);
        return;
    }
    if let [command, file, rest @ ..] = &args[..]
        && command == "heights"
    {
        let seed = rest.first().and_then(|s| s.parse().ok()).unwrap_or(SEED);
        screenshot::take_heights(file, seed);
        return;
    }
    if let [command, file] = &args[..]
        && command == "ecology"
    {
        print!("{}", taiga_sim::species::report::table());
        if let Err(error) = ecology::draw(file) {
            eprintln!("couldn't draw {file}: {error}");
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
    if args[0] == "house"
        && let Some(result) = house::run(&args[1..])
    {
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    match screenshot::Options::parse(&args) {
        Some(mut options) => screenshot::take(&mut options),
        None => {
            eprintln!("{USAGE}\n       {}", house::USAGE);
            std::process::exit(2);
        }
    }
}
