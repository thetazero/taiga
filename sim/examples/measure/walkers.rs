//! Players for a server that's tried out: so many join, and run around in circles until this is stopped. They have the same
//! keys each time, so they go on from where they were.
//!
//! If the server has a password, it's in `TAIGA_PASSWORD`, as it is for the server.
//!
//! `cargo run --release -p taiga-sim --example measure -- walkers ADDRESS [COUNT]`

use std::time::{Duration, Instant};
use taiga_sim::{Action, Client, Input, Key, Refusal, UNNAMED};

/// How long each frame of theirs takes.
const FRAME: Duration = Duration::from_millis(16);

pub fn main() {
    let mut args = crate::args();
    let address = args.next().expect("the address of a server comes first");
    let count = args.next().map_or(2, |count| count.parse().expect("how many players is a number"));
    let walkers: Vec<_> = (1..=count)
        .map(|n| {
            let address = address.clone();
            std::thread::spawn(move || walk(&address, n))
        })
        .collect();
    walkers.into_iter().for_each(|walker| walker.join().expect("a player went on until they were gone"));
}

fn walk(address: &str, n: u8) {
    let key = Key::from_secret([n; 32]);
    let password = std::env::var("TAIGA_PASSWORD").ok();
    let mut client = match Client::join(address, &key, UNNAMED, password.as_deref()) {
        Ok(client) => client,
        Err(Refusal::Password { .. }) => give_up(n, "it needs another password"),
        Err(Refusal::Gone(why) | Refusal::Other(why)) => give_up(n, &why),
    };
    let at = client.entities.me.player.pos.floor();
    println!("player {n} is at {}, {}", at.x, at.z);
    let mut last = Instant::now();
    while !client.is_lost() {
        let passed = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        // Each in circles of another size.
        client.act(Action::Look { right: passed * 0.1 * f32::from(n), up: 0.0 });
        if client.entities.me.death.is_some() {
            client.act(Action::Respawn);
        }
        let input = Input { walk: glam::Vec2::Y, jump: true, run: true, ..Default::default() };
        client.frame(input, false, passed, |_| {});
        std::thread::sleep(FRAME.saturating_sub(last.elapsed()));
    }
    give_up(n, "the connection was lost");
}

/// Without all of them, it isn't what was asked for.
fn give_up(n: u8, why: &str) -> ! {
    eprintln!("player {n} isn't there: {why}");
    std::process::exit(1)
}
