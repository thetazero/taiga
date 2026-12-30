//! Gets the game, keeps it up to date, and starts it: see `docs/launcher.md`.

// Otherwise Windows opens a terminal, too.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod applications;
mod look;
mod notes;
mod releases;
mod slides;
mod start;
mod store;
mod version;
mod web;
mod window;

use app::App;
use store::Store;
use taiga_say::say;

const USAGE: &str = "\
usage: taiga-launcher
       taiga-launcher --screenshot FILE.png [--size WIDTH,HEIGHT] [--scale SCALE] [--click X,Y]... [--after SECONDS]
                      [--updating PART]
       (draws the window without opening one, after clicking there, with the pictures as they are after so long,
       and as if this part of a newer launcher was there, from 0 to 1)";

struct Screenshot {
    file: String,
    size: [f32; 2],
    scale: f32,
    clicks: Vec<egui::Pos2>,
    after: f32,
    updating: Option<f32>,
}

fn pair(text: &str) -> Option<[f32; 2]> {
    let (a, b) = text.split_once(',')?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

/// None if they make no sense.
fn screenshot(args: &[String]) -> Option<Screenshot> {
    let mut asked = Screenshot {
        file: String::new(),
        size: window::SIZE,
        scale: 1.0,
        clicks: Vec::new(),
        after: 0.0,
        updating: None,
    };
    for option in args.chunks(2) {
        let [name, value] = option else { return None };
        match name.as_str() {
            "--screenshot" => asked.file.clone_from(value),
            "--size" => asked.size = pair(value)?,
            "--scale" => asked.scale = value.parse().ok()?,
            "--click" => asked.clicks.push(pair(value)?.into()),
            "--after" => asked.after = value.parse().ok()?,
            "--updating" => asked.updating = Some(value.parse().ok()?),
            _ => return None,
        }
    }
    (!asked.file.is_empty()).then_some(asked)
}

fn main() {
    // Also if it's not in the window's own thread: a launcher that's missing something is broken. See `start`.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        report(panic);
        std::process::exit(101);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let asked = screenshot(&args);
    if asked.is_none() && !args.is_empty() {
        say!("{USAGE}");
        std::process::exit(2);
    }
    let Some(store) = Store::own() else {
        say!("This system doesn't say where to keep things");
        std::process::exit(1);
    };
    // That one is running now.
    let Some(up) = start::newest(&store) else { return };
    let context = egui::Context::default();
    let mut app = App::new(&context, store, up);
    let done = match asked {
        Some(Screenshot { file, size, scale, clicks, after, updating }) => {
            app.skip(after);
            if let Some(part) = updating {
                app.pretend_to_update(part);
            }
            let picture = window::picture(&context, &mut app, size, scale, &clicks);
            // A newer launcher draws it, if that runs now.
            if app.is_replaced() {
                return;
            }
            picture.and_then(|picture| picture.save(file).map_err(|error| error.to_string()))
        }
        None => window::run(context, app),
    };
    if let Err(error) = done {
        say!("{error}");
        std::process::exit(1);
    }
}
