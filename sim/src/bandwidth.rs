//! How much goes over the network between a server and someone who joined it, and what takes the most. Run it with
//! `cargo test --release -p taiga-sim bandwidth -- --ignored --nocapture --test-threads 1`.

use crate::animals::{Animal, Kind};
use crate::chunk::SIZE;
use crate::client::Client;
use crate::hash::HashMap;
use crate::net::{Message, Reader, Writer};
use crate::news::{News, Question, Teller};
use crate::ranks::Sorts;
use crate::server::{Heard, Link, Request, Server};
use crate::{Block, ChunkPos, DAY, FAR_VIEW, Input, LOAD_RADIUS, PlayerId, Sim, climate};
use glam::{IVec3, Vec3};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HOST: PlayerId = PlayerId(1);
const GUEST: PlayerId = PlayerId(2);
const RATE: usize = 60;
/// What the headers of a packet take, of TCP and IP, and how much fits in one.
const HEADERS: usize = 52;
const PACKET: usize = 1448;
/// How often the game asks about water, in ticks.
const SURFACES: usize = 6;
const RUNNING_WATER: usize = 20;
/// How long to wait for someone who can't walk yet, in seconds.
const PATIENCE: usize = 90;

/// What's on its way, as a wire.
#[derive(Clone, Default)]
struct Wire(Arc<Mutex<VecDeque<u8>>>);

impl Wire {
    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Wire {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        self.0.lock().unwrap().read(to)
    }
}

/// One way: what's sent is turned into bytes and back, as over the network.
struct Way<T: Message> {
    wire: Wire,
    from: Writer<Wire>,
    to: Reader<Wire>,
    /// What each side knows of what was told.
    known: [T::Told; 2],
    bytes: usize,
    packets: usize,
}

impl<T: Message> Way<T> {
    fn new() -> Self {
        let wire = Wire::default();
        let (from, to) = (Writer::new(wire.clone()).unwrap(), Reader::new(wire.clone(), 1 << 28).unwrap());
        Self { wire, from, to, known: [T::Told::default(), T::Told::default()], bytes: 0, packets: 0 }
    }

    /// Also returns how many bytes it took, and what they were before they were compressed.
    fn pass(&mut self, message: &T) -> (T, usize, Vec<u8>) {
        let bytes = message.write(&mut self.known[0]);
        self.from.write(&bytes).unwrap();
        let size = self.wire.len();
        self.bytes += size;
        self.packets += size.div_ceil(PACKET);
        (T::read(&self.to.read().unwrap(), &mut self.known[1]).unwrap(), size, bytes)
    }
}

/// A part of the news, compressed on its own.
struct Part {
    to: Writer<Wire>,
    wire: Wire,
    bytes: usize,
    /// Before that.
    raw: usize,
}

/// Someone who joined a world, whose host is in it too.
struct Guest {
    server: Server,
    client: Client,
    asked: Receiver<Vec<Request>>,
    told: Receiver<News>,
    news: Sender<News>,
    _here: Receiver<Heard>,
    up: Way<Vec<Request>>,
    down: Way<News>,
    parts: HashMap<&'static str, Part>,
    /// How many bytes of news there were in each second.
    seconds: Vec<usize>,
    ticks: usize,
    input: Input,
    /// How fast the connection is, in bytes per second, and what's still on its way: when it's there.
    speed: f64,
    on_way: VecDeque<(f64, News)>,
    busy_until: f64,
    /// How long it took to turn news into bytes and back.
    coding: Duration,
}

impl Guest {
    fn join(mut sim: Sim) -> Self {
        sim.start_as(HOST);
        crate::made::settle(&mut sim);
        let (load_radius, (here, _)) = (sim.world.load_radius(), channel());
        let mut server = Server::of(sim, None, here);
        let (telling, told) = channel();
        server.hear(Heard::Joined { client: 1, player: GUEST.into(), news: telling });
        let (link, asked, _here, news) = Link::new(true);
        let mut down = Way::new();
        let (first, _, bytes) = down.pass(&told.recv().unwrap());
        news.send(first).unwrap();
        let client = Client::of(link, load_radius).unwrap();
        let mut guest = Self {
            server,
            client,
            asked,
            told,
            news,
            _here,
            up: Way::new(),
            down,
            parts: HashMap::default(),
            seconds: Vec::new(),
            ticks: 0,
            input: Input::default(),
            speed: f64::INFINITY,
            on_way: VecDeque::new(),
            busy_until: 0.0,
            coding: Duration::ZERO,
        };
        guest.add_parts(&bytes);
        guest
    }

    /// Of the last news, which was this.
    fn add_parts(&mut self, bytes: &[u8]) {
        let mut from = 0;
        for &(name, to) in &self.down.known[0].parts {
            let part = self.parts.entry(name).or_insert_with(|| {
                let wire = Wire::default();
                Part { to: Writer::new(wire.clone()).unwrap(), wire, bytes: 0, raw: 0 }
            });
            part.raw += to - from;
            part.to.write(&bytes[from..to]).unwrap();
            part.bytes += part.wire.len();
            part.wire.0.lock().unwrap().clear();
            from = to;
        }
    }

    fn sim(&mut self) -> &mut Sim {
        &mut self.server.sim
    }

    fn tick(&mut self) {
        let now = self.ticks as f64 / RATE as f64;
        self.server.tick();
        for news in self.told.try_iter().collect::<Vec<_>>() {
            let begun = Instant::now();
            let (news, size, bytes) = self.down.pass(&news);
            self.coding += begun.elapsed();
            self.add_parts(&bytes);
            self.busy_until = self.busy_until.max(now) + size as f64 / self.speed;
            self.on_way.push_back((self.busy_until, news));
            let second = self.ticks / RATE;
            self.seconds.resize(second + 1, 0);
            self.seconds[second] += size;
        }
        while self.on_way.front().is_some_and(|n| n.0 <= now) {
            self.news.send(self.on_way.pop_front().unwrap().1).unwrap();
        }
        // As the game asks.
        if self.client.is_answered() {
            let asks = |every: usize| self.ticks.is_multiple_of(every);
            let questions = [(SURFACES, Question::Surfaces), (RUNNING_WATER, Question::RunningWater)];
            self.client.ask(questions.into_iter().filter(|q| asks(q.0)).map(|q| q.1));
        }
        self.client.answers();
        self.client.frame(self.input, false, 1.0 / RATE as f32, |_| ());
        for requests in self.asked.try_iter() {
            for request in self.up.pass(&requests).0 {
                self.server.hear(Heard::Said(1, request));
            }
        }
        self.ticks += 1;
    }

    fn play(&mut self, seconds: f64) {
        (0..(seconds * RATE as f64) as usize).for_each(|_| self.tick());
    }

    /// Count from now on.
    fn count(&mut self) {
        (self.up.bytes, self.up.packets) = (0, 0);
        (self.down.bytes, self.down.packets) = (0, 0);
        self.parts.values_mut().for_each(|part| (part.bytes, part.raw) = (0, 0));
        self.seconds.clear();
        self.ticks = 0;
        self.busy_until = 0.0;
        self.coding = Duration::ZERO;
    }

    fn report(&self, what: &str) {
        let seconds = self.ticks as f64 / RATE as f64;
        let kb = |bytes: usize| bytes as f64 / 1000.0;
        let most = self.seconds.iter().copied().max().unwrap_or(0);
        println!("\n{what}, {seconds:.0} s:");
        for (name, bytes, packets) in
            [("down", self.down.bytes, self.down.packets), ("up", self.up.bytes, self.up.packets)]
        {
            println!(
                "  {name:<4} {:>8.1} kB, {:>6.2} kB/s, and {:>5.2} kB/s of headers",
                kb(bytes),
                kb(bytes) / seconds,
                kb(packets * HEADERS) / seconds
            );
        }
        println!("  most in a second: {:.1} kB; {:.2} ms of coding a tick", kb(most), {
            self.coding.as_secs_f64() * 1000.0 / self.ticks as f64
        });
        let mut parts: Vec<_> = self.parts.iter().filter(|(_, p)| p.bytes > 0).collect();
        parts.sort_by_rank(|(_, p)| std::cmp::Reverse(p.bytes));
        for (name, part) in parts.iter().take(9) {
            println!("    {name:<14} {:>8.1} kB of {:>9.1}", kb(part.bytes), kb(part.raw));
        }
    }

    /// Move the guest over the ground, as fast as they run. Nothing is in their way.
    fn travel(&mut self, seconds: usize) {
        for _ in 0..seconds * 4 {
            self.sim().as_player(GUEST, |sim| {
                let to = sim.entities.me.player.pos + Vec3::X * 7.0 / 4.0;
                let y = sim.world.prepare(to.x.floor() as i32, to.z.floor() as i32).y;
                sim.entities.me.player.pos = to.with_y(y + 0.01);
                sim.entities.me.player.hold_still();
            });
            self.play(0.25);
        }
    }

    fn around(&mut self) -> IVec3 {
        self.sim().entities.me.player.pos.floor().as_ivec3()
    }

    /// The highest that isn't air near the host.
    fn top(&mut self, x: i32, z: i32) -> IVec3 {
        let at = self.around() + IVec3::new(x, 0, z);
        let sim = self.sim();
        let y = (1..crate::chunk::HEIGHT).rev().find(|&y| sim.world.at(at.with_y(y)).is_some_and(|b| b != Block::Air));
        at.with_y(y.unwrap_or(at.y))
    }
}

fn world(when: f64) -> Sim {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.time = when;
    sim.world.time = when;
    sim.world.waits = true;
    sim
}

/// When it snows as hard as it does, or not at all, in winter.
fn winter(snows: bool) -> f64 {
    let sim = Sim::new(1, 1);
    let mut time = climate::WINTER;
    loop {
        let here = climate::Weather::new(1, time).at(sim.entities.me.player.pos);
        if if snows { here.snowfall > 0.8 } else { here.snowfall == 0.0 && !climate::is_night(time) } {
            return time;
        }
        time += 20.0;
    }
}

fn joined(when: f64) -> Guest {
    let mut guest = Guest::join(world(when));
    guest.play(20.0);
    guest.count();
    guest
}

#[test]
#[ignore = "it only measures"]
fn bandwidth_of_joining() {
    let mut guest = Guest::join(world(DAY / 2.0));
    let there = |guest: &Guest| guest.client.world.chunks.count();
    while there(&guest) < guest.server.sim.world.chunks.count() * 9 / 10 {
        guest.tick();
    }
    guest.report("Joining a new world");

    let mut sim = world(DAY / 2.0);
    for pos in crate::ChunkPos::new(0, 0).within(40) {
        sim.world.make_chunk(pos);
    }
    let mut guest = Guest::join(sim);
    guest.play(60.0);
    guest.report("Joining a world of which 5000 chunks are explored");
}

/// How far behind someone is who plays while the land around them and the horizon still come, over connections this slow.
/// `WORLD` is a saved one that's explored as far as they see, such as `server/tests/cost.rs` makes.
#[test]
#[ignore = "it only measures"]
fn lag_after_joining() {
    let file = std::env::var("WORLD").expect("there's a world to join");
    let now = |guest: &Guest| guest.ticks as f64 / RATE as f64;
    for speed in [30e3, 60e3, 120e3, 250e3] {
        let mut sim = crate::worlds::read(file.as_ref(), LOAD_RADIUS).unwrap();
        sim.world.see_far(FAR_VIEW / SIZE);
        sim.finish_far_view();
        let mut guest = Guest::join(sim);
        guest.speed = speed;
        while guest.client.loading.is_some() {
            guest.tick();
        }
        println!("at {:.0} kB/s: in after {:.1} s", speed / 1000.0, now(&guest));
        let here = ChunkPos::containing(guest.client.entities.me.player.pos);
        let is_near = |client: &Client, pos: &ChunkPos| client.world.chunk(*pos).is_some();
        let is_far = |client: &Client, pos: &ChunkPos| client.world.land.seen(pos.x * SIZE, pos.z * SIZE).is_some();
        type IsThere<'a> = &'a dyn Fn(&Client, &ChunkPos) -> bool;
        let parts: [(&str, i32, IsThere); 2] =
            [("all near them", LOAD_RADIUS, &is_near), ("the horizon", FAR_VIEW / SIZE - 1, &is_far)];
        for (what, radius, is_there) in parts {
            let (all, mut lags) = (here.within(radius), vec![0.0_f64]);
            while !all.iter().all(|pos| is_there(&guest.client, pos)) {
                for _ in 0..RATE / 2 {
                    guest.tick();
                    lags.push((guest.busy_until - now(&guest)).max(0.0));
                }
            }
            let (average, most) = (lags.iter().sum::<f64>() / lags.len() as f64, lags.into_iter().fold(0.0, f64::max));
            println!("  {what} after {:.1} s, {average:.1} s behind meanwhile, {most:.1} at most", now(&guest));
        }
    }
}

#[test]
#[ignore = "it only measures"]
fn bandwidth_of_standing_still() {
    let mut guest = joined(DAY / 2.0);
    guest.play(30.0);
    guest.report("Standing still in summer");
}

#[test]
#[ignore = "it only measures"]
fn bandwidth_of_walking() {
    let mut guest = joined(DAY / 2.0);
    guest.travel(40);
    guest.report("Running through new land");
}

#[test]
#[ignore = "it only measures"]
fn bandwidth_of_busy_places() {
    for (what, i) in [("animals", 0), ("flowing water", 1), ("fires", 2), ("falling snow", 3), ("all of that", 4)] {
        let is = |n: usize| i == n || i == 4;
        let mut sim = world(if is(3) { winter(true) } else { winter(false) });
        sim.animals.spawning = false;
        let mut guest = Guest::join(sim);
        guest.play(15.0);
        if is(0) {
            let kinds = [Kind::Deer, Kind::Hare, Kind::Grouse, Kind::Wolf, Kind::Jay];
            for n in 0..40 {
                let at = guest.top(n % 8 * 5 - 20, n / 8 * 5 - 12);
                let pos = at.as_vec3() + Vec3::new(0.5, 1.0, 0.5);
                guest.sim().entities.animals.push(Animal::at(kinds[n as usize % kinds.len()], pos));
            }
        }
        if is(2) {
            for n in 0..6 {
                let at = guest.top(n * 3 - 9, -6) + IVec3::Y;
                guest.sim().world.set(at, Block::of_fire(600.0));
                guest.sim().fires.insert(at, 600.0);
                let at = guest.top(n * 3 - 9, -9) + IVec3::Y;
                guest.sim().world.set(at, Block::Torch);
            }
        }
        let from: Vec<_> = (0..6).map(|n| guest.top(n * 4 - 12, 14) + IVec3::Y * 3).collect();
        for second in 0..35 {
            if second == 5 {
                guest.count();
            }
            // More and more of it, as out of springs.
            if is(1) {
                from.iter().for_each(|&p| guest.sim().world.set(p, Block::Water));
            }
            guest.play(1.0);
        }
        guest.report(&format!("A place with {what}"));
    }
}

/// When a night starts in which it snows hard.
fn snowy_night() -> f64 {
    let at = Sim::new(1, 1).entities.me.player.pos;
    let falls = |time: f64| climate::Weather::new(1, time).at(at).snowfall;
    let snow = |from: f64| (0..60).map(|i| falls(from + f64::from(i) * 10.0)).sum::<f32>() / 60.0;
    let mut time = climate::WINTER;
    while climate::is_night(time) || !climate::is_night(time + 10.0) || snow(time) < 0.6 {
        time += 10.0;
        assert!(time < climate::WINTER * 2.0 + 20.0 * DAY, "it never snows that hard");
    }
    time - 20.0
}

#[test]
#[ignore = "it only measures"]
fn bandwidth_of_waking_up() {
    let night = snowy_night();
    for speed in [f64::INFINITY, 250e3, 120e3, 60e3] {
        let mut sim = world(night);
        (sim.animals.spawning, sim.collapses) = (false, false);
        let mut guest = Guest::join(sim);
        guest.play(40.0);
        guest.count();
        guest.server.sleep_tick = Duration::MAX;
        guest.speed = speed;
        for id in [HOST, GUEST] {
            guest.sim().as_player(id, |sim| {
                // Each has a hut of their own, or they'd be snowed in.
                let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(id.0 as i32 * 4, 0, 3);
                let range = |from: i32, to: i32| from..=to;
                for (x, y, z) in
                    range(-1, 1).flat_map(|x| range(0, 2).flat_map(move |y| range(-1, 2).map(move |z| (x, y, z))))
                {
                    let inside = x == 0 && y < 2 && (0..2).contains(&z);
                    sim.world.set(foot + IVec3::new(x, y, z), if inside { Block::Air } else { Block::Planks });
                }
                for (p, is_head) in [(foot, false), (foot + IVec3::Z, true)] {
                    sim.world.set(p, Block::of_bed(is_head, IVec3::Z));
                }
                sim.heal();
                sim.go_to_sleep(foot);
                assert!(sim.entities.me.sleep.is_some());
            });
        }
        // So that nothing wakes them before the morning.
        while guest.server.sim.all_sleep() {
            guest.sim().each(|sim| sim.heal());
            guest.tick();
        }
        let (woke, hour) = (guest.ticks, guest.server.sim.hour());
        assert!(
            woke > 10 * RATE && !guest.server.sim.is_night(),
            "they woke up at {hour}, {:?}",
            guest.sim().entities.me.vitals
        );
        let asleep = guest.ticks;
        // Once their own game knows that they're awake, which it does after all that was sent before.
        let late = |guest: &Guest| !guest.client.walks() || guest.client.time < guest.server.sim.time - 1.0;
        while late(&guest) && guest.ticks < woke + PATIENCE * RATE {
            guest.tick();
        }
        let wait = (guest.ticks - woke) as f64 / RATE as f64;
        let still = if late(&guest) { "still can't" } else { "can" };
        println!("\nAt {} kB/s, they {still} walk {wait:.1} s after the night", speed / 1000.0);
        if speed.is_infinite() {
            guest.play(5.0);
            guest.report(&format!("{} s asleep while it snows hard, and waking up", asleep / RATE));
        }
    }
}

/// How long the log of what changed gets while a server is left running. Run it with `WORLD=save.taiga HOURS=3`, on a copy
/// of a save, which isn't changed.
#[test]
#[ignore = "it only measures"]
fn bandwidth_of_a_server_that_was_left_running() {
    let of = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} isn't set"));
    let mut sim = crate::worlds::read(of("WORLD").as_ref(), LOAD_RADIUS).unwrap();
    // Someone is there all the time.
    let mut teller = Teller::default();
    println!("minutes  changes in the log, kB  memory of all, MB");
    for turn in 0..=of("HOURS").parse::<usize>().unwrap() * 4 {
        if turn > 0 {
            for _ in 0..RATE * 60 * 15 {
                sim.heal();
                sim.tick(&Input::default());
                teller.tell(&sim, Vec::new(), usize::MAX);
            }
        }
        let log = sim.world.log();
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let memory = status.lines().find_map(|line| line.strip_prefix("VmRSS:")?.split_whitespace().next());
        println!(
            "{:7} {:18} {:5} {:15}",
            turn * 15,
            log.len(),
            size_of_val(log) / 1000,
            memory.map_or(0, |kb| kb.parse::<usize>().unwrap() / 1000)
        );
    }
}
