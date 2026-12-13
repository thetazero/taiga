//! A separate server: runs a world with nobody's game open, for players to join by address.

use std::path::{Path, PathBuf};
use taiga_sim::server::{Host, Start};
use taiga_sim::{LOAD_RADIUS, PORT, worlds};

const USAGE: &str = "\
usage: taiga-server [WORLD.taiga] [--port PORT] [--seed SEED]
       (runs a world for others to join, until it's stopped with Ctrl+C; if there's none in that file, it starts a new one)";

#[derive(PartialEq, Debug)]
struct Options {
    /// Where the world is, or is to be.
    file: Option<PathBuf>,
    port: u16,
    /// Of a new world.
    seed: Option<u32>,
}

impl Options {
    fn parse(args: &[String]) -> Option<Self> {
        let mut options = Self { file: None, port: PORT, seed: None };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--port" => options.port = args.next()?.parse().ok()?,
                "--seed" => options.seed = Some(args.next()?.parse().ok()?),
                file if !file.starts_with('-') && options.file.is_none() => options.file = Some(file.into()),
                _ => return None,
            }
        }
        Some(options)
    }
}

fn run(options: Options) -> Result<(), String> {
    let file = options.file.unwrap_or_else(|| {
        worlds::go_to_own_folder();
        Path::new(worlds::FOLDER).join("Server").with_extension(worlds::EXTENSION)
    });
    let start = if file.exists() {
        if options.seed.is_some() {
            return Err(format!("{} has its seed already", file.display()));
        }
        Start::Load(file.clone())
    } else if file.extension().is_some_and(|e| e == worlds::EXTENSION) {
        eprintln!("Starting a new world in {}.", file.display());
        Start::New(file.clone(), options.seed.unwrap_or_else(worlds::new_seed))
    } else {
        // It's more likely a typo.
        return Err(format!("there's no {}, and a new world has to end in .{}", file.display(), worlds::EXTENSION));
    };
    let host = Host::start(start, LOAD_RADIUS, options.port)
        .map_err(|error| format!("couldn't run {}: {error}", file.display()))?;
    ctrlc::set_handler(host.stopper()).map_err(|error| error.to_string())?;
    eprintln!("{} is on day {}. Join it at {}. Ctrl+C saves and stops it.", file.display(), host.day, host.address);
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
    fn options_are_understood() {
        let parse = |text: &str| Options::parse(&text.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(parse(""), Some(Options { file: None, port: PORT, seed: None }));
        let all = Options { file: Some("a.taiga".into()), port: 25000, seed: Some(7) };
        assert_eq!(parse("--port 25000 a.taiga --seed 7"), Some(all));
        assert!(["--port", "--port x", "a.taiga b.taiga", "--help"].iter().all(|text| parse(text).is_none()));
    }
}
