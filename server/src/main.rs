//! A separate server: runs a world with nobody's game open, for players to join by address.

mod settings;

use settings::Settings;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use taiga_sim::climate::year_and_day;
use taiga_sim::server::{Host, Start, Took};
use taiga_sim::{
    Guard, LOAD_RADIUS, LONGEST_PASSWORD, PORT, Rules, countdown, crash, fits_password, kept, metrics, opening, worlds,
};

const USAGE: &str = "\
usage: taiga-server [WORLD] [--port PORT] [--password PASSWORD] [--whitelist FILE] [--seed SEED] [--cheats]
       [--hardcore] [--ticks] [--metrics PORT]
       (runs a world for others to join, until it's stopped with Ctrl+C. WORLD is the name of one that's in the game, or a file
       that ends in .taiga: if there's none in that file, it starts a new one.
       --whitelist is a file that says who can join: an ID on each line, and a name after it. Players copy theirs under Join a
       world. It's read again whenever it changes, and whoever's taken off it is kicked.
       --seed, --cheats and --hardcore are for that. Later, change the last two in the .json file next to it.
       --ticks tells every 5 seconds how long the ticks took, of which 60 a second have to fit.
       --metrics is another port than 24544 for http://.../metrics, which tells Prometheus how the server is doing.
       How many can play at once, and when it opens, is in taiga-server.json next to the world, which is written when it
       first starts)";

#[derive(PartialEq, Debug)]
struct Options {
    /// Where the world is, or is to be, or what it's called in the game.
    file: Option<PathBuf>,
    port: u16,
    /// What others need to join. Without one, anyone can.
    password: Option<String>,
    /// The file that says who can. Without one, it's anyone.
    whitelist: Option<PathBuf>,
    /// Of a new world.
    seed: Option<u32>,
    /// The same.
    rules: Rules,
    /// Whether to tell how long ticks take.
    ticks: bool,
    /// The port to tell how it's doing at.
    metrics: u16,
}

impl Options {
    fn parse(args: &[String]) -> Option<Self> {
        let mut options = Self {
            file: None,
            port: PORT,
            password: None,
            whitelist: None,
            seed: None,
            rules: Rules::default(),
            ticks: false,
            metrics: metrics::PORT,
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--port" => options.port = args.next()?.parse().ok()?,
                "--password" => options.password = Some(args.next()?.clone()),
                "--whitelist" => options.whitelist = Some(args.next()?.into()),
                "--seed" => options.seed = Some(args.next()?.parse().ok()?),
                "--cheats" => options.rules.cheats = true,
                "--metrics" => options.metrics = args.next()?.parse().ok()?,
                "--ticks" => options.ticks = true,
                "--hardcore" => options.rules.hardcore = true,
                file if !file.starts_with('-') && options.file.is_none() => options.file = Some(file.into()),
                _ => return None,
            }
        }
        Some(options)
    }
}

/// `tests/cost.rs` reads this.
fn tell_ticks(took: &Took) {
    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
    let average = ms(took.total) / f64::from(took.ticks);
    eprintln!("Ticks: {average:.2} ms on average, {:.1} ms the longest, {} late", ms(took.longest), took.late);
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

fn run(options: Options) -> Result<(), String> {
    if options.password.as_ref().is_some_and(|password| !fits_password(password)) {
        return Err(format!("a password needs 1 to {LONGEST_PASSWORD} letters, digits or the like"));
    }
    // Before it goes to another folder.
    let whitelist = options.whitelist.map(std::path::absolute).transpose().map_err(|error| error.to_string())?;
    // Better to know now if it isn't there than after starting a new world.
    if let Some(Err(error)) = whitelist.as_ref().map(std::fs::File::open) {
        return Err(format!("couldn't read the whitelist: {error}"));
    }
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
    options.password.iter().for_each(|password| crash::hide(password));
    crash::report_to(file.with_file_name(crash::FOLDER), "taiga-server");
    let start = if file.exists() {
        if options.seed.is_some() {
            return Err(format!("{} has its seed already", file.display()));
        }
        if options.rules != Rules::default() {
            let rules = Rules::file(&file);
            return Err(format!("{} is there already: change its rules in {}", file.display(), rules.display()));
        }
        Start::Load(file.clone())
    } else if file.extension().is_some_and(|e| e == worlds::EXTENSION) {
        eprintln!("Starting a new world in {}. That can take a minute.", file.display());
        Start::New(file.clone(), options.seed.unwrap_or_else(worlds::new_seed), options.rules)
    } else {
        // It's more likely a typo.
        return Err(format!("there's no {}, and a new world has to end in .{}", file.display(), worlds::EXTENSION));
    };
    let settings_file = Settings::file(&file)?;
    let settings = Settings::load(&settings_file)?;
    let opens = settings.opens.map(|opening| opening.at);
    let who = match (options.password.is_some(), whitelist.is_some()) {
        (true, true) => "with its password, if you're on its whitelist",
        (true, false) => "with its password",
        (false, true) => "if you're on its whitelist",
        (false, false) => "without a password",
    };
    let host = Host::start(
        start,
        LOAD_RADIUS,
        options.port,
        Guard { password: options.password, whitelist, most: settings.max_players, opens },
        options.ticks.then_some(tell_ticks),
    )
    .map_err(|error| format!("couldn't run {}: {error}", file.display()))?;
    // Players can do without it.
    match metrics::serve(options.metrics) {
        Ok(()) => eprintln!("How it's doing is on port {}, at /metrics.", options.metrics),
        Err(error) => eprintln!("Couldn't open port {} for /metrics: {error}", options.metrics),
    }
    ctrlc::set_handler(host.stopper()).map_err(|error| error.to_string())?;
    eprintln!("Until its world is ready, whoever joins at {} is told that it's starting up.", host.address);
    let day = host.ready().map_err(|error| format!("couldn't run {}: {error}", file.display()))?;
    let (year, day) = year_and_day(day);
    eprintln!(
        "{} is in year {year}, on day {day}. Join it at {}, {who}. Ctrl+C saves and stops it.",
        file.display(),
        host.address
    );
    let most = settings.max_players.map_or("any number of".into(), |most| format!("up to {most}"));
    eprintln!("It takes {most} players at once. Change that in {}, and start it again.", settings_file.display());
    if let Some(left) = opens.and_then(|at| opening::left(at, SystemTime::now())) {
        eprintln!("It opens in {}. Until then, whoever joins waits.", countdown(left));
    }
    host.wait().map_err(|error| format!("couldn't save: {error}"))?;
    eprintln!("Saved.");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(options) = Options::parse(&args) else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    if let Err(error) = run(options) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn options_are_understood() {
        let parse = |text: &str| Options::parse(&text.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(
            parse(""),
            Some(Options {
                file: None,
                port: PORT,
                password: None,
                whitelist: None,
                seed: None,
                rules: Rules::default(),
                ticks: false,
                metrics: metrics::PORT,
            })
        );
        let all = Options {
            file: Some("a.taiga".into()),
            port: 25000,
            password: Some("owl".into()),
            whitelist: Some("friends.txt".into()),
            seed: Some(7),
            rules: Rules { cheats: true, hardcore: true },
            ticks: true,
            metrics: 25001,
        };
        assert_eq!(
            parse(
                "--port 25000 a.taiga --password owl --whitelist friends.txt \
                 --hardcore --cheats --ticks --seed 7 --metrics 25001"
            ),
            Some(all)
        );
        assert!(
            ["--port", "--port x", "--password", "--whitelist", "a.taiga b.taiga", "--help"]
                .iter()
                .all(|text| parse(text).is_none())
        );
    }
}
