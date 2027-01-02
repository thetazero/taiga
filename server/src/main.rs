//! A separate server: runs a world with nobody's game open, for players to join by address.

mod ask;
mod settings;

use ask::Question;
use settings::Settings;
use std::env::VarError;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use taiga_say::say;
use taiga_sim::climate::year_and_day;
use taiga_sim::server::{Host, Start, Took};
use taiga_sim::{
    Guard, LOAD_RADIUS, Origin, Rules, banned_file, countdown, crash, kept, metrics, opening, ops_file, worlds,
};

const USAGE: &str = "\
usage: taiga-server [WORLD] [--settings FILE] [--seed SEED] [--cheats] [--hardcore] [--advancements] [--ticks]
       taiga-server animals [KIND] [--port PORT]
       taiga-server where PLAYER [--port PORT]
       (runs a world for others to join, until it's stopped with Ctrl+C. WORLD is the name of one that's in the game, or a file
       that ends in .taiga: if there's none in that file, it starts a new one.
       --seed, --cheats, --hardcore and --advancements are for that. Later, change the last three in the .json file next to it.
       A seed is a number, or like v2-7 to have the land made by the second world gen, which is being worked on.
       --ticks tells every 5 seconds how long the ticks took, of which 60 a second have to fit.
       Its password, whitelist and ports, how many can play at once, and when it opens, are in taiga-server.json next to the
       world, which is written when it first starts. Worlds in the same folder share it: with --settings, one has another.
       The second asks a server that runs on this machine how many animals there are, or where those of a kind are, like
       moose. The third asks where a player is, by name or ID, or was when they left, as x / y / z.
       PORT is its ask_port, if that's another than usual)";

#[derive(PartialEq, Debug)]
struct Options {
    /// Where the world is, or is to be, or what it's called in the game.
    file: Option<PathBuf>,
    /// The file with its settings, if it's another than the one next to the world.
    settings: Option<PathBuf>,
    /// Of a new world.
    origin: Option<Origin>,
    /// The same.
    rules: Rules,
    /// Whether to tell how long ticks take.
    ticks: bool,
}

impl Options {
    fn parse(args: &[String]) -> Option<Self> {
        let mut options = Self { file: None, settings: None, origin: None, rules: Rules::default(), ticks: false };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--settings" => options.settings = Some(args.next()?.into()),
                "--seed" => options.origin = Some(args.next()?.parse().ok()?),
                "--cheats" => options.rules.cheats = true,
                "--ticks" => options.ticks = true,
                "--hardcore" => options.rules.hardcore = true,
                "--advancements" => options.rules.advancements = true,
                file if !file.starts_with('-') && options.file.is_none() => options.file = Some(file.into()),
                _ => return None,
            }
        }
        Some(options)
    }
}

/// What to ask a server that runs, and at which port, if that's what these are for.
fn asked(args: &[String]) -> Option<Result<(u16, Question), String>> {
    if !Question::FIRST.contains(&args.first()?.as_str()) {
        return None;
    }
    let (mut port, mut words, mut args) = (ask::PORT, Vec::new(), args.iter());
    while let Some(arg) = args.next() {
        if arg == "--port" {
            let Some(given) = args.next().and_then(|port| port.parse().ok()) else {
                return Some(Err("--port needs the number of a port".into()));
            };
            port = given;
        } else {
            words.push(arg.as_str());
        }
    }
    Some(Question::parse(&words.join(" ")).map(|question| (port, question)))
}

/// `tests/cost.rs` reads this.
fn tell_ticks(took: &Took) {
    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
    let average = ms(took.total) / f64::from(took.ticks);
    say!("Ticks: {average:.2} ms on average, {:.1} ms the longest, {} late", ms(took.longest), took.late);
}

/// Whether it's what a world is called, and not a file.
fn is_name(file: &Path) -> bool {
    file.components().count() == 1 && file.extension().is_none_or(|e| e != worlds::EXTENSION)
}

/// Where the world of this name is.
fn saved(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let world = worlds::list(folder).into_iter().find(|world| world.name == name);
    world.map(|world| world.path).ok_or_else(|| {
        // It's more likely a typo than a new one.
        format!(
            "there's no {name} in {}, and the file of a new world has to end in .{}",
            folder.display(),
            worlds::EXTENSION
        )
    })
}

/// What the environment says, which is how a container is told.
fn told(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        // Going on without it could let everyone in.
        Err(VarError::NotUnicode(_)) => Err(format!("{name} isn't text")),
    }
}

fn run(options: Options) -> Result<(), String> {
    // Before it goes to another folder.
    let settings_file = options.settings.map(std::path::absolute).transpose().map_err(|error| error.to_string())?;
    let file = match options.file {
        Some(file) if file.exists() || !is_name(&file) => file,
        name => {
            kept::go_there();
            let folder = std::env::current_dir().map_err(|error| error.to_string())?.join(worlds::FOLDER);
            match name {
                Some(name) => saved(&folder, &name.to_string_lossy())?,
                None => folder.join("Server").with_extension(worlds::EXTENSION),
            }
        }
    };
    crash::report_to(file.with_file_name(crash::FOLDER), "taiga-server");
    let start = if file.exists() {
        if options.origin.is_some() {
            return Err(format!("{} has its seed already", file.display()));
        }
        if options.rules != Rules::default() {
            let rules = Rules::file(&file);
            return Err(format!("{} is there already: change its rules in {}", file.display(), rules.display()));
        }
        Start::Load(file.clone())
    } else if file.extension().is_some_and(|e| e == worlds::EXTENSION) {
        say!("Starting a new world in {}. That can take a minute.", file.display());
        Start::New(file.clone(), options.origin.unwrap_or_else(|| worlds::new_seed().into()), options.rules)
    } else {
        // It's more likely a typo.
        return Err(format!("there's no {}, and a new world has to end in .{}", file.display(), worlds::EXTENSION));
    };
    let settings_file = match settings_file {
        Some(named) => Settings::named(named, &file)?,
        None => Settings::file(&file)?,
    };
    let settings = Settings::load(&settings_file)?.given(told("TAIGA_PASSWORD")?, told("TAIGA_WHITELIST")?);
    settings.password.iter().for_each(|password| crash::hide(password));
    let whitelist = settings.check(&settings_file)?;
    let advancements = settings.advancements(&settings_file)?;
    let opens = settings.opens.map(|opening| opening.at);
    let who = match (settings.password.is_some(), whitelist.is_some()) {
        (true, true) => "with its password, if you're on its whitelist",
        (true, false) => "with its password",
        (false, true) => "if you're on its whitelist",
        (false, false) => "without a password",
    };
    let host = Host::start(
        start,
        LOAD_RADIUS,
        settings.port,
        Guard {
            password: settings.password,
            whitelist,
            ops: Some(ops_file(&file)),
            banned: Some(banned_file(&file)),
            most: settings.max_players,
            opens,
        },
        settings.public_waypoints,
        advancements,
        options.ticks.then_some(tell_ticks),
    )
    .map_err(|error| format!("couldn't run {}: {error}", file.display()))?;
    // Players can do without it.
    match metrics::serve(settings.metrics_port) {
        Ok(()) => say!("How it's doing is on port {}, at /metrics.", settings.metrics_port),
        Err(error) => say!("Couldn't open port {} for /metrics: {error}", settings.metrics_port),
    }
    ctrlc::set_handler(host.stopper()).map_err(|error| error.to_string())?;
    say!("Until its world is ready, whoever joins at {} is told that it's starting up.", host.address);
    let day = host.ready().map_err(|error| format!("couldn't run {}: {error}", file.display()))?;
    if let Some(own) = &settings.advancements
        && !Rules::read(&file)?.unwrap_or_default().advancements
    {
        let rules = Rules::file(&file);
        say!("Those in {} can't be earned: advancements are off in {}.", own.display(), rules.display());
    }
    let (year, day) = year_and_day(day);
    say!(
        "{} is in year {year}, on day {day}. Join it at {}, {who}. Ctrl+C saves and stops it.",
        file.display(),
        host.address
    );
    let most = settings.max_players.map_or("any number of".into(), |most| format!("up to {most}"));
    say!("It takes {most} players at once. Change that in {}, and start it again.", settings_file.display());
    say!(
        "Its ops are in {}: add yourself, by the ID that the game shows under Join a server.",
        ops_file(&file).display()
    );
    // Players can do without this too.
    match ask::serve(settings.ask_port, host.asker()) {
        Ok(()) => say!(
            "On this machine, `taiga-server animals` tells what lives in it, and `taiga-server where PLAYER` where a player is."
        ),
        Err(error) => {
            say!("Couldn't open port {} for `taiga-server animals` and `where`: {error}", settings.ask_port)
        }
    }
    if let Some(left) = opens.and_then(|at| opening::left(at, SystemTime::now())) {
        say!("It opens in {}. Until then, whoever joins waits.", countdown(left));
    }
    host.wait().map_err(|error| format!("couldn't save: {error}"))?;
    say!("Saved.");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(asked) = asked(&args) {
        match asked.and_then(|(port, question)| ask::ask(port, question)) {
            // Whoever reads it may have seen enough, like `head`.
            Ok(answer) => drop(std::io::stdout().write_all(answer.as_bytes())),
            Err(error) => {
                say!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let Some(options) = Options::parse(&args) else {
        say!("{USAGE}");
        std::process::exit(2);
    };
    if let Err(error) = run(options) {
        say!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::WorldGen;

    #[test]
    fn worlds_go_by_name_or_by_file() {
        assert!(["World 1", "v1.2"].iter().all(|name| is_name(Path::new(name))));
        assert!(["World 1.taiga", "saves/World 1", "/data/a.taiga"].iter().all(|file| !is_name(Path::new(file))));
        let folder = std::env::temp_dir().join(format!("taiga-server-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("World 1.taiga");
        std::fs::write(&file, "").unwrap();
        assert_eq!(saved(&folder, "World 1"), Ok(file));
        assert!(saved(&folder, "World 2").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_running_server_is_asked_about_animals_and_players() {
        let asked = |text: &str| asked(&text.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(asked("animals"), Some(Ok((ask::PORT, Question::Animals))));
        let bats = Question::Where(taiga_sim::animals::Kind::Bat);
        assert_eq!(asked("animals --port 7 bat"), Some(Ok((7, bats))));
        assert_eq!(asked("where Old Bear --port 7"), Some(Ok((7, Question::Player("Old Bear".into())))));
        assert!(
            ["where", "animals unicorn", "animals --port", "animals --port x"]
                .iter()
                .all(|a| asked(a).unwrap().is_err())
        );
        assert!(["", "animals.taiga", "World --ticks"].iter().all(|text| asked(text).is_none()));
    }

    #[test]
    fn options_are_understood() {
        let parse = |text: &str| Options::parse(&text.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(
            parse(""),
            Some(Options { file: None, settings: None, origin: None, rules: Rules::default(), ticks: false })
        );
        let all = Options {
            file: Some("a.taiga".into()),
            settings: Some("b.json".into()),
            origin: Some(Origin { worldgen: WorldGen::V2, seed: 7 }),
            rules: Rules { cheats: true, hardcore: true, advancements: true },
            ticks: true,
        };
        assert_eq!(
            parse("--hardcore a.taiga --settings b.json --cheats --advancements --ticks --seed v2-7"),
            Some(all)
        );
        assert!(
            ["--seed", "--seed x", "--settings", "--password owl", "a.taiga b.taiga", "--help"]
                .iter()
                .all(|text| parse(text).is_none())
        );
    }
}
