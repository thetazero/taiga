//! How much of a processor and how much memory a server takes, with nobody there, one player, and some far from each other.
//! Run it on Linux with `cargo test --release -p taiga-server --test cost -- --ignored --nocapture --test-threads 1`.
//!
//! `TAIGA_EXPLORED` is a folder to keep the worlds in that `cost_of_land` makes, as that takes minutes.
//!
//! `TAIGA_SERVER` is another server to measure, such as one built differently. It has to be of the same version, or it lets nobody in.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use taiga_sim::news::Question;
use taiga_sim::worlds::Saver;
use taiga_sim::{Client, DAY, FAR_VIEW, Input, Key, LOAD_RADIUS, MORNING, PlayerId, Sim, climate};

/// `TAIGA_PORT` is another, to measure two at a time.
static PORT: LazyLock<u16> =
    LazyLock::new(|| std::env::var("TAIGA_PORT").map_or(24_599, |port| port.parse().expect("it's a number")));
const FRAME: Duration = Duration::from_micros(16_667);
/// How far apart the players are, in blocks, so that nothing is loaded for two of them.
const APART: i32 = 900;
/// How long it's left alone first, and how long it's measured for, in seconds.
const WARM_UP: f64 = 45.0;
const MEASURED: f64 = 40.0;
/// The system counts processor time in these parts of a second.
const JIFFIES: f64 = 100.0;

/// A world where this many players have been, far from each other.
fn make(file: &Path, players: i32, time: f64) {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.time = time;
    for n in 0..players {
        let id = PlayerId(n as u128 + 1);
        sim.join(id);
        sim.as_player(id, |sim| {
            let at = sim.player.pos.floor().as_ivec3();
            sim.player.pos = sim.world.prepare(at.x + n % 2 * APART, at.z + n / 2 * APART);
            sim.player.previous_pos = sim.player.pos;
        });
    }
    Saver::new(file.into(), None).finish(&mut sim).unwrap();
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn start(file: &Path) -> Self {
        let server = std::env::var("TAIGA_SERVER").unwrap_or_else(|_| env!("CARGO_BIN_EXE_taiga-server").into());
        let mut command = Command::new(server);
        command.arg(file).args(["--port", &PORT.to_string()]).stdout(Stdio::null());
        Self(command.spawn().unwrap())
    }

    /// For how many seconds each kind of its threads has run.
    fn ran(&self) -> BTreeMap<String, f64> {
        let mut all = BTreeMap::new();
        for task in std::fs::read_dir(format!("/proc/{}/task", self.0.id())).unwrap().flatten() {
            let Ok(stat) = std::fs::read_to_string(task.path().join("stat")) else { continue };
            let (name, rest) = stat.split_once('(').unwrap().1.rsplit_once(')').unwrap();
            let fields: Vec<_> = rest.split_whitespace().collect();
            let jiffies: f64 = fields[11].parse::<f64>().unwrap() + fields[12].parse::<f64>().unwrap();
            *all.entry(name.to_string()).or_default() += jiffies / JIFFIES;
        }
        all
    }

    /// Its memory, in megabytes: now, and the most so far.
    fn memory(&self) -> [f64; 2] {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.0.id())).unwrap();
        ["VmRSS:", "VmHWM:"].map(|name| {
            let line = status.lines().find_map(|line| line.strip_prefix(name)).unwrap();
            line.split_whitespace().next().unwrap().parse::<f64>().unwrap() / 1000.0
        })
    }
}

/// Have them all play for a while, as the game does.
fn play(clients: &mut [Client], seconds: f64, walks: bool) {
    let start = Instant::now();
    let mut frame = 0;
    while start.elapsed().as_secs_f64() < seconds {
        for client in &mut *clients {
            let mut input = Input { run: walks, jump: walks, ..Input::default() };
            input.walk.y = f32::from(u8::from(walks));
            if client.is_answered() && frame % 6 == 0 {
                client.ask([Question::Surfaces].into_iter().chain((frame % 18 == 0).then_some(Question::RunningWater)));
            }
            client.answers();
            client.frame(input, false, FRAME.as_secs_f32(), |_| ());
            assert!(!client.is_lost());
        }
        frame += 1;
        std::thread::sleep((FRAME * frame).saturating_sub(start.elapsed()));
    }
}

/// They join a server once it lets them in.
fn join(players: i32) -> Vec<Client> {
    let address = format!("127.0.0.1:{}", *PORT);
    (0..players)
        .map(|n| {
            let key = Key::from_secret([n as u8 + 1; 32]);
            let join = || Client::join(&address, &key, PlayerId(n as u128 + 1), None).ok();
            let mut tries = (0..1000).map(|_| join().or_else(|| (std::thread::sleep(FRAME * 12), None).1));
            tries.find_map(|client| client).expect("it lets them in")
        })
        .collect()
}

fn measure(what: &str, players: i32, time: f64, walks: bool) {
    let folder = std::env::temp_dir().join(format!("taiga-cost-{}", std::process::id()));
    let file = folder.join("cost.taiga");
    make(&file, players, time);
    let server = Server::start(&file);
    let mut clients = join(players);
    play(&mut clients, WARM_UP, false);
    let (before, start) = (server.ran(), Instant::now());
    play(&mut clients, MEASURED, walks);
    let (after, seconds) = (server.ran(), start.elapsed().as_secs_f64());
    let [now, most] = server.memory();
    let joining: f64 = before.values().sum();
    let parts: Vec<_> = after.iter().map(|(name, ran)| (name, ran - before.get(name).unwrap_or(&0.0))).collect();
    let percent = |ran: f64| ran / seconds * 100.0;
    let total = percent(parts.iter().map(|p| p.1).sum());
    print!("{what:<34} {total:>6.2}% of a core, {now:>5.0} MB ({most:>5.0} at most), {joining:>5.1} s to get there:");
    parts.iter().filter(|p| p.1 > 0.0).for_each(|(name, ran)| print!(" {name} {:.2}%", percent(*ran)));
    println!();
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}

/// A world where someone looked around at so many places, each out of sight of the others.
fn explore(file: &Path, places: i32) {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.world.see_far(FAR_VIEW / taiga_sim::chunk::SIZE);
    let (home, mut saver) = (sim.player.pos, Saver::new(file.into(), None));
    for n in (0..places).rev() {
        let at = home.floor().as_ivec3();
        sim.player.pos = sim.world.prepare(at.x + n * (2 * FAR_VIEW + 200), at.z);
        sim.player.previous_pos = sim.player.pos;
        sim.finish_far_view();
        saver.finish(&mut sim).unwrap();
    }
}

/// How much memory it takes with one player, by how much was ever explored.
#[test]
#[ignore = "it only measures"]
fn cost_of_land() {
    let kept =
        std::env::var("TAIGA_EXPLORED").map_or_else(|_| std::env::temp_dir().join("taiga-explored"), PathBuf::from);
    std::fs::create_dir_all(&kept).unwrap();
    for places in [1, 2, 4] {
        let made = kept.join(format!("{places}.taiga"));
        if !made.exists() {
            explore(&made, places);
        }
        let file = kept.join("played.taiga");
        // A server first looks at the whole world, once, which takes a lot more. That's the same however much was explored.
        let survey = file.with_extension("survey");
        if !survey.exists() {
            std::fs::copy(&made, &file).unwrap();
            let server = Server::start(&file);
            let mut clients = join(1);
            (0..300).take_while(|_| !survey.exists()).for_each(|_| play(&mut clients, 1.0, false));
            assert!(survey.exists());
            println!("the world was surveyed with {:.0} MB at most", server.memory()[1]);
        }
        std::fs::copy(&made, &file).unwrap();
        let start = Instant::now();
        let server = Server::start(&file);
        let mut clients = join(1);
        let took = start.elapsed().as_secs_f64();
        let [_, loading] = server.memory();
        play(&mut clients, 20.0, false);
        let [now, most] = server.memory();
        println!(
            "{places} far views: {} MB file, open after {took:.1} s with {loading:.0} MB at most, then {now:.0} MB ({most:.0} at most)",
            std::fs::metadata(&made).unwrap().len() >> 20
        );
    }
}

#[test]
#[ignore = "it only measures"]
fn cost_of_nobody() {
    measure("nobody", 0, MORNING, false);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_one() {
    measure("one player, summer", 1, MORNING, false);
    measure("one player who walks", 1, MORNING, true);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_four() {
    measure("four far apart, summer", 4, MORNING, false);
    measure("four far apart, walking", 4, MORNING, true);
    measure("four far apart, winter", 4, climate::WINTER + 2.0 * DAY, false);
}
