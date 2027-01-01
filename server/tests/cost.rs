//! How much of a processor and how much memory a server takes, with nobody there, one player, and some far from each other.
//! Run it on Linux with `cargo test --release -p taiga-server --test cost -- --ignored --nocapture --test-threads 1`.
//!
//! `TAIGA_EXPLORED` is a folder to keep the worlds in that have been explored as far as can be seen, as making those takes minutes.
//!
//! `TAIGA_CORES` are the only cores that the server may use, like `0,2`, to see how it does on a small one. Run the test itself on
//! others then, with `taskset`, so that the players don't take from those.
//!
//! `TAIGA_SERVER` is another server to measure, such as one built differently. It has to be of the same version, or it lets nobody in.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use taiga_sim::news::Question;
use taiga_sim::worlds::Saver;
use taiga_sim::{ChunkPos, Client, DAY, FAR_VIEW, Input, Key, LOAD_RADIUS, MORNING, PlayerId, Sim, climate};

/// `TAIGA_PORT` is another, to measure two at a time.
static PORT: LazyLock<u16> =
    LazyLock::new(|| std::env::var("TAIGA_PORT").map_or(24_599, |port| port.parse().expect("it's a number")));
const FRAME: Duration = Duration::from_micros(16_667);
/// How far apart the players are, in blocks, so that nothing is loaded for two of them.
const APART: i32 = 900;
/// The same, so that they all see the same land.
const TOGETHER: i32 = 4;
/// The same, so that they don't even see any of the same land.
const FAR_APART: i32 = 2 * FAR_VIEW + 200;
/// How long it's left alone first, and how long it's measured for, in seconds.
const WARM_UP: f64 = 45.0;
/// It saves once a minute, so at least once in that.
const MEASURED: f64 = 70.0;
/// The system counts processor time in these parts of a second.
const JIFFIES: f64 = 100.0;

/// Where the worlds are kept that take long to make.
fn kept() -> PathBuf {
    let kept = std::env::var("TAIGA_EXPLORED");
    let kept = kept.map_or_else(|_| std::env::temp_dir().join("taiga-explored"), PathBuf::from);
    std::fs::create_dir_all(&kept).unwrap();
    kept
}

/// A world where this many players have been, this far from each other. They may have stayed until there was land as far as
/// they see.
fn make(file: &Path, players: i32, apart: i32, time: f64, explored: bool) {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.time = time;
    for n in 0..players {
        let id = PlayerId(n as u128 + 1);
        sim.join(id);
        sim.as_player(id, |sim| {
            let at = sim.entities.me.player.pos.floor().as_ivec3();
            sim.entities.me.player.pos = sim.world.prepare(at.x + n * apart, at.z);
            sim.entities.me.player.previous_pos = sim.entities.me.player.pos;
        });
    }
    if explored {
        sim.world.see_far(FAR_VIEW / taiga_sim::chunk::SIZE);
        sim.finish_far_view();
    }
    Saver::new(file.into(), None).finish(&mut sim).unwrap();
}

/// What the server says of its last ticks: how long they took on average and at most, in milliseconds, and how many were late.
type Ticks = [f64; 3];

struct Server(Child, Receiver<Ticks>);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn start(file: &Path) -> Self {
        let server = std::env::var("TAIGA_SERVER").unwrap_or_else(|_| env!("CARGO_BIN_EXE_taiga-server").into());
        let mut command = match std::env::var("TAIGA_CORES") {
            Ok(cores) => {
                let mut command = Command::new("taskset");
                command.args(["-c", &cores]).arg(server);
                command
            }
            Err(_) => Command::new(server),
        };
        std::fs::write(file.with_file_name("taiga-server.json"), format!("{{\"port\": {}}}", *PORT)).unwrap();
        command.arg(file).arg("--ticks").stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let (told, ticks) = channel();
        let lines = BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok);
        std::thread::spawn(move || {
            for line in lines {
                let Some(ticks) = line.strip_prefix("Ticks: ") else {
                    eprintln!("{line}");
                    continue;
                };
                let numbers: Vec<f64> = ticks.split(' ').filter_map(|word| word.parse().ok()).collect();
                let _ = told.send(numbers.try_into().expect("it's these three"));
            }
        });
        Self(child, ticks)
    }

    /// How its ticks were since this was last asked.
    fn ticks(&self) -> String {
        let all: Vec<Ticks> = self.1.try_iter().collect();
        if all.is_empty() {
            return "no ticks".into();
        }
        let average = all.iter().map(|t| t[0]).sum::<f64>() / all.len() as f64;
        let longest = all.iter().map(|t| t[1]).fold(0.0, f64::max);
        let late: f64 = all.iter().map(|t| t[2]).sum();
        format!("ticks of {average:.1} ms, {longest:.0} ms at most, {late} late")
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

/// Have them all play for a while, as the game does. Those who walk turn when they're stuck.
fn play(clients: &mut [Client], seconds: f64, walks: bool) {
    let start = Instant::now();
    let mut frame = 0;
    let mut ways: Vec<_> = clients.iter().map(|client| (0.0_f32, client.entities.me.player.pos)).collect();
    while start.elapsed().as_secs_f64() < seconds {
        for (client, (way, was)) in clients.iter_mut().zip(&mut ways) {
            let mut input = Input { run: walks, jump: walks, ..Input::default() };
            if walks {
                (input.walk.x, input.walk.y) = way.sin_cos();
                if frame % 120 == 119 {
                    if (client.entities.me.player.pos - *was).length() < 2.0 {
                        *way += 2.0;
                    }
                    *was = client.entities.me.player.pos;
                }
            }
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

/// They join a server once it lets them in, all at once.
fn join(players: i32) -> Vec<Client> {
    let address = format!("127.0.0.1:{}", *PORT);
    let join = &|n| {
        let key = Key::from_secret([n as u8 + 1; 32]);
        let mut tries = (0..5000).map(|_| {
            let joined = Client::join(&address, &key, PlayerId(n as u128 + 1), None).ok();
            joined.or_else(|| (std::thread::sleep(FRAME * 12), None).1)
        });
        tries.find_map(|client| client).expect("it lets them in")
    };
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..players).map(|n| scope.spawn(move || join(n))).collect();
        all.into_iter().map(|joined| joined.join().unwrap()).collect()
    })
}

/// Put a world here that's explored as far as they see. It's made the first time.
fn copy_explored(players: i32, apart: i32, time: f64, file: &Path) {
    let made = kept().join(format!("{players}-players-{apart}-apart-{time}.taiga"));
    let survey = made.with_extension("survey");
    if !made.exists() {
        // So that there's none if it's stopped.
        let unfinished = made.with_extension("unfinished.taiga");
        make(&unfinished, players, apart, time, true);
        std::fs::rename(unfinished, &made).unwrap();
    }
    std::fs::copy(&made, file).unwrap();
    if !survey.exists() {
        // It's there once the server lets them in.
        let server = Server::start(file);
        join(1);
        drop(server);
        std::fs::copy(file.with_extension("survey"), &survey).unwrap();
        std::fs::copy(&made, file).unwrap();
    }
    std::fs::copy(&survey, file.with_extension("survey")).unwrap();
}

/// How much it takes while they stand still, and then while they walk, if they do. Unless it's explored, the land that they see is
/// generated meanwhile.
fn measure(what: &str, players: i32, apart: i32, time: f64, explored: bool, walks: &[bool]) {
    let folder = std::env::temp_dir().join(format!("taiga-cost-{}", std::process::id()));
    let file = folder.join("cost.taiga");
    std::fs::create_dir_all(&folder).unwrap();
    if explored {
        copy_explored(players, apart, time, &file);
    } else {
        make(&file, players, apart, time, false);
    }
    let server = Server::start(&file);
    let mut clients = join(players);
    println!("{what}: {:.0?} MB once all are in", server.memory());
    play(&mut clients, WARM_UP, false);
    let joining: f64 = server.ran().values().sum();
    println!("  warming up: {joining:.1} s of a core since it started, {:.0?} MB, {}", server.memory(), server.ticks());
    for &walks in walks {
        let from: Vec<_> = clients.iter().map(|client| client.entities.me.player.pos).collect();
        let (before, start) = (server.ran(), Instant::now());
        play(&mut clients, MEASURED, walks);
        let (after, seconds) = (server.ran(), start.elapsed().as_secs_f64());
        let [now, most] = server.memory();
        let parts: Vec<_> = after.iter().map(|(name, ran)| (name, ran - before.get(name).unwrap_or(&0.0))).collect();
        let percent = |ran: f64| ran / seconds * 100.0;
        let total = percent(parts.iter().map(|p| p.1).sum());
        let does = if walks { "walking" } else { "standing" };
        println!("  {does}: {total:.1}% of a core, {now:.0} MB ({most:.0} at most), {}", server.ticks());
        print!("    of which");
        parts.iter().filter(|p| p.1 > 0.0).for_each(|(name, ran)| print!(" {name} {:.1}%", percent(*ran)));
        println!();
        if walks {
            let went =
                clients.iter().zip(from).map(|(client, from)| (client.entities.me.player.pos - from).length().round());
            println!("    who went {:?} blocks", went.collect::<Vec<_>>());
        }
    }
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}

/// A world where someone looked around at so many places, each out of sight of the others.
fn explore(file: &Path, places: i32) {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.world.see_far(FAR_VIEW / taiga_sim::chunk::SIZE);
    let (home, mut saver) = (sim.entities.me.player.pos, Saver::new(file.into(), None));
    for n in (0..places).rev() {
        let at = home.floor().as_ivec3();
        sim.entities.me.player.pos = sim.world.prepare(at.x + n * (2 * FAR_VIEW + 200), at.z);
        sim.entities.me.player.previous_pos = sim.entities.me.player.pos;
        sim.finish_far_view();
        saver.finish(&mut sim).unwrap();
    }
}

/// How much memory it takes with one player, by how much was ever explored.
#[test]
#[ignore = "it only measures"]
fn cost_of_land() {
    let kept = kept();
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
    measure("nobody", 0, APART, MORNING, false, &[false]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_one() {
    measure("one player, summer", 1, APART, MORNING, false, &[false, true]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_in_summer() {
    measure("five far apart, summer", 5, FAR_APART, MORNING, true, &[false]);
}

/// Its longest tick while someone joins, and with them all while they load.
#[test]
#[ignore = "it only measures"]
fn cost_of_one_who_joins() {
    measure("one player joins, summer", 1, FAR_APART, MORNING, true, &[]);
}

/// How long someone waits who joins where the land exists, but isn't loaded, and until all of it is there. Someone else plays
/// far away.
#[test]
#[ignore = "it only measures"]
fn time_to_join() {
    let folder = std::env::temp_dir().join(format!("taiga-cost-{}", std::process::id()));
    let file = folder.join("cost.taiga");
    std::fs::create_dir_all(&folder).unwrap();
    copy_explored(2, FAR_APART, MORNING, &file);
    let server = Server::start(&file);
    let mut clients = join(1);
    play(&mut clients, 10.0, false);
    let start = Instant::now();
    let (address, key) = (format!("127.0.0.1:{}", *PORT), Key::from_secret([2; 32]));
    clients.push(Client::join(&address, &key, PlayerId(2), None).ok().expect("it lets them in"));
    let waited = start.elapsed();
    let near = ChunkPos::containing(clients[1].entities.me.player.pos).within(LOAD_RADIUS);
    while near.iter().any(|pos| clients[1].world.chunk(*pos).is_none()) {
        play(&mut clients, 0.1, false);
    }
    println!("in after {waited:.1?}, all near them there after {:.1?}, {}", start.elapsed(), server.ticks());
    let along = || (-FAR_VIEW..=FAR_VIEW).step_by(64);
    let far = along().flat_map(|x| along().map(move |z| (x, z))).filter(|(x, z)| x * x + z * z < FAR_VIEW * FAR_VIEW);
    let here = clients[1].entities.me.player.pos.floor().as_ivec3();
    let far: Vec<_> = far.map(|(x, z)| (here.x + x, here.z + z)).collect();
    let is_there = |client: &Client| far.iter().filter(|(x, z)| client.world.land.seen(*x, *z).is_some()).count();
    while is_there(&clients[1]) < far.len() * 99 / 100 {
        assert!(start.elapsed().as_secs() < 90, "only {} of {} are there", is_there(&clients[1]), far.len());
        play(&mut clients, 0.2, false);
    }
    println!("the horizon after {:.1?}, {}, {:.0?} MB", start.elapsed(), server.ticks(), server.memory());
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_who_join() {
    measure("five far apart join, summer", 5, FAR_APART, MORNING, true, &[]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_who_walk() {
    measure("five far apart, summer", 5, FAR_APART, MORNING, true, &[true]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_in_winter() {
    measure("five far apart, winter", 5, FAR_APART, climate::WINTER + 2.0 * DAY, true, &[false, true]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_together() {
    measure("five together, summer", 5, TOGETHER, MORNING, true, &[false, true]);
}

#[test]
#[ignore = "it only measures"]
fn cost_of_five_in_new_land() {
    measure("five in new land, summer", 5, APART, MORNING, false, &[false, true]);
}

/// How often memory is looked at, and over how long it has to stay about the same, in seconds.
const LOOK: f64 = 5.0;
const STEADY: f64 = 60.0;
/// How much more it may be after that, of what it was.
const SAME: f64 = 0.01;
/// How long to wait for that, once all are in, in seconds.
const MOST: f64 = 300.0;

/// Whether memory no longer grows, by how much there was at each `LOOK`.
fn is_steady(memory: &[f64]) -> bool {
    let looks = (STEADY / LOOK) as usize;
    let Some((_, last)) = memory.split_at_checked(memory.len().wrapping_sub(looks + 1)) else { return false };
    let most = last.iter().fold(0.0, |most: f64, &now| most.max(now));
    most <= last[0] * (1.0 + SAME)
}

#[test]
fn memory_is_steady_once_it_has_hardly_grown_for_a_minute() {
    let after = |looks: usize, grows: f64| (0..looks).map(|i| 1000.0 + i as f64 * grows).collect::<Vec<_>>();
    assert!(!is_steady(&[]) && !is_steady(&after(12, 0.0)), "it's too early to tell");
    assert!(is_steady(&after(13, 0.0)) && is_steady(&after(13, 0.5)) && !is_steady(&after(13, 1.0)));
    // It only counts how it was in the last minute.
    assert!(is_steady(&[vec![10.0; 5], after(13, 0.0)].concat()));
}

/// What memory gets to with five players this far apart who stand still. `.github/workflows/memory.yml` runs this, and
/// `tools/memory-report.py` reads what it writes to `TAIGA_MEMORY`: at each look, for how many seconds the server has run and
/// how many MB it takes, and then the rest.
fn measure_memory(apart: i32) {
    let folder = std::env::temp_dir().join(format!("taiga-memory-{}", std::process::id()));
    let file = folder.join("memory.taiga");
    std::fs::create_dir_all(&folder).unwrap();
    copy_explored(5, apart, MORNING, &file);
    let (server, start) = (Server::start(&file), Instant::now());
    let mut clients = join(5);
    let joined = start.elapsed().as_secs_f64();
    let (mut memory, mut looks) = (Vec::new(), Vec::new());
    while !is_steady(&memory) && start.elapsed().as_secs_f64() < joined + MOST {
        play(&mut clients, LOOK, false);
        memory.push(server.memory()[0]);
        looks.push(format!("[{:.0}, {:.0}]", start.elapsed().as_secs_f64(), memory[memory.len() - 1]));
    }
    let report = format!(
        "{{\"joined\": {joined:.0}, \"steady\": {}, \"most\": {:.0}, \"ticks\": \"{}\", \"memory\": [{}]}}\n",
        is_steady(&memory),
        server.memory()[1],
        server.ticks(),
        looks.join(", ")
    );
    println!("{report}");
    if let Ok(to) = std::env::var("TAIGA_MEMORY") {
        std::fs::write(to, report).unwrap();
    }
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
#[ignore = "it only measures"]
fn memory_of_five_apart() {
    measure_memory(FAR_APART);
}

#[test]
#[ignore = "it only measures"]
fn memory_of_five_together() {
    measure_memory(TOGETHER);
}

/// Only make the world for that, to be kept.
fn make_explored(apart: i32) {
    let file = std::env::temp_dir().join(format!("taiga-explored-{}.taiga", std::process::id()));
    copy_explored(5, apart, MORNING, &file);
    let _ = std::fs::remove_file(file.with_extension("survey"));
    let _ = std::fs::remove_file(file);
}

#[test]
#[ignore = "it only makes a world"]
fn explored_for_five_apart() {
    make_explored(FAR_APART);
}

#[test]
#[ignore = "it only makes a world"]
fn explored_for_five_together() {
    make_explored(TOGETHER);
}
