//! Plays the game by itself without a window, as if on a screen that shows 60 frames per second, and tells how many of them
//! come too late.

use crate::chat::Chat;
use crate::hud::Screen;
use crate::render::{Renderer, open_gpu};
use crate::settings::{Setting, Settings};
use crate::{SEED, screenshot};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use taiga_sim::chunk::SIZE;
use taiga_sim::server::Start;
use taiga_sim::worlds::{self, Saver};
use taiga_sim::{Action, ChunkPos, Client, DAY, FAR_VIEW, Input, LOAD_RADIUS, Sim, UNNAMED};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// How many frames can be on their way to the screen.
const QUEUED: usize = 2;
/// How fast the player turns while walking, in radians per second, so that new land keeps coming into view.
const TURN: f32 = 0.1;

/// In how many frames to look once at how much land is there.
const LOOKS: usize = 10;
/// How far apart to look for land in the far view, in blocks.
const STEP: i32 = 64;

pub struct Options {
    settings: Settings,
    size: (u32, u32),
    seconds: f32,
    /// How long it goes on before it's counted.
    warm_up: f32,
    seed: u32,
    save: Option<PathBuf>,
    walks: bool,
    /// How fast to fly as a spectator instead, in blocks a second.
    flies: Option<f32>,
    hour: Option<f64>,
    /// Whether to wait for a strong storm, from that hour on.
    storm: bool,
    /// The same for heavy rain.
    rain: bool,
    /// Whether the land is there from the start as far as can be seen, as where someone has been for a while.
    known: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Option<Self> {
        let mut options = Self {
            settings: Settings::default(),
            size: (1920, 1080),
            seconds: 60.0,
            warm_up: 10.0,
            seed: SEED,
            save: None,
            walks: true,
            flies: None,
            hour: None,
            storm: false,
            rain: false,
            known: false,
        };
        for pair in args.chunks(2) {
            let [name, value] = pair else { return None };
            match name.as_str() {
                "--low-graphics" => {
                    let low = value.parse::<bool>().ok()?;
                    options.settings.set(Setting::LowGraphics, f32::from(u8::from(low)));
                }
                "--view-distance" => options.settings.set(Setting::ViewDistance, value.parse().ok()?),
                "--size" => {
                    let (width, height) = value.split_once(',')?;
                    options.size = (width.parse().ok()?, height.parse().ok()?);
                }
                "--seconds" => options.seconds = value.parse().ok()?,
                "--warm-up" => options.warm_up = value.parse().ok()?,
                "--seed" => options.seed = value.parse().ok()?,
                "--save" => options.save = Some(value.into()),
                "--hour" => options.hour = Some(value.parse().ok()?),
                "--storm" => options.storm = value.parse().ok()?,
                "--rain" => options.rain = value.parse().ok()?,
                "--known" => options.known = value.parse().ok()?,
                "--fly" => options.flies = Some(value.parse().ok()?),
                "--walk" => options.walks = value.parse().ok()?,
                _ => return None,
            }
        }
        Some(options)
    }
}

/// How long the parts of a frame took.
#[derive(Clone, Copy, Default)]
struct Took {
    client: Duration,
    update: Duration,
    draw: Duration,
    wait: Duration,
    whole: Duration,
    /// By how much it missed its turn.
    late: Duration,
}

/// How much of the land that should be there is.
struct There {
    /// The share of the chunks that should be loaded.
    near: f32,
    /// The share of those that are drawn.
    drawn: f32,
    /// The share of the far view that's known.
    far: f32,
    /// How far ahead of the player chunks are loaded without a gap, in chunks.
    ahead: i32,
}

impl There {
    fn now(client: &Client, renderer: &Renderer) -> Self {
        let share = |all: Vec<bool>| all.iter().filter(|&&is| is).count() as f32 / all.len() as f32;
        let pos = client.player.pos.floor().as_ivec3();
        let center = ChunkPos::of_block(pos.x, pos.z);
        let is_loaded = |pos: &ChunkPos| client.world.chunk(*pos).is_some();
        let look = client.player.look_direction();
        let is_ahead = |by: &i32| {
            let at = pos + (look * (by * SIZE) as f32).as_ivec3();
            is_loaded(&ChunkPos::of_block(at.x, at.z))
        };
        let along = || (-FAR_VIEW..=FAR_VIEW).step_by(STEP as usize);
        let far = along().flat_map(|x| along().map(move |z| (x, z)));
        let far = far.filter(|(x, z)| x * x + z * z <= FAR_VIEW * FAR_VIEW).map(|(x, z)| (pos.x + x, pos.z + z));
        let land = &client.world.land;
        Self {
            near: share(center.within(LOAD_RADIUS).iter().map(is_loaded).collect()),
            // Those at the edge wait for what's beside them.
            drawn: share(center.within(LOAD_RADIUS - 1).iter().map(|pos| renderer.draws(pos)).collect()),
            far: share(far.map(|(x, z)| land.seen(x, z).is_some()).collect()),
            ahead: (0..=LOAD_RADIUS).take_while(is_ahead).count() as i32 - 1,
        }
    }

    fn report(all: &[Self]) {
        let tell = |name: &str, part: fn(&Self) -> f32| {
            let average = all.iter().map(part).sum::<f32>() / all.len() as f32;
            let least = all.iter().map(part).fold(f32::INFINITY, f32::min);
            println!("{name}: {average:.0} on average, {least:.0} at least");
        };
        tell("% of near chunks that were there", |t| t.near * 100.0);
        tell("% of near chunks that were drawn", |t| t.drawn * 100.0);
        tell("% of the far view that was there", |t| t.far * 100.0);
        tell("chunks loaded straight ahead", |t| t.ahead as f32);
    }
}

pub fn run(options: &Options) {
    let file = std::env::temp_dir().join(format!("taiga-bench-{}.taiga", std::process::id()));
    prepare(options, &file);
    let opened = Instant::now();
    let mut client = Client::start(Start::Load(file.clone()), LOAD_RADIUS, UNNAMED).expect("couldn't start the world");
    println!("loaded in {:.1} s", opened.elapsed().as_secs_f32());
    let (adapter, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let (width, height) = options.size;
    let mut renderer = Renderer::new(device.clone(), queue, &client.world.land, screenshot::FORMAT, width, height);
    renderer.settings = options.settings;
    let view = screenshot::picture(&device, options.size).create_view(&Default::default());
    println!("on {}, with {} threads at once", adapter.get_info().name, cores());

    let mut submitted = std::collections::VecDeque::new();
    let mut frames: Vec<Took> = Vec::new();
    let (mut settled, mut went) = (None, 0.0);
    let (mut spectates, mut there) = (false, Vec::new());
    // Loading a new world takes far longer than the warm-up.
    let first = Instant::now();
    let mut last = first;
    let mut due = last + FRAME;
    let (mut counted_from, mut busy) = (None, HashMap::new());
    loop {
        let begun = Instant::now();
        let passed = (begun - last).as_secs_f32().min(0.1);
        last = begun;
        let since_first = (begun - first).as_secs_f32();
        if counted_from.is_none() && since_first > options.warm_up {
            counted_from = Some(begun);
            busy = busy_threads();
            frames.clear();
            went = 0.0;
        }
        if counted_from.is_some_and(|from| (begun - from).as_secs_f32() > options.seconds) {
            break;
        }
        let mut took = Took::default();
        let before = client.player.pos;
        if options.flies.is_some() && !client.player.is_spectating() && !spectates {
            client.act(Action::Spectate);
            spectates = true;
        }
        if options.walks && options.flies.is_none() {
            client.act(Action::Look { right: passed * TURN, up: 0.0 });
        }
        let walk = glam::Vec2::new(0.0, f32::from(u8::from(options.walks)));
        let flies = options.flies.unwrap_or_default();
        let jump = options.walks && options.flies.is_none();
        let input = Input { walk, jump, run: options.walks, flies, ..Default::default() };
        client.frame(input, false, passed, |_| {});
        went += (client.player.pos - before).with_y(0.0).length();
        took.client = begun.elapsed();
        if counted_from.is_some() && frames.len().is_multiple_of(LOOKS) {
            there.push(There::now(&client, &renderer));
        }

        let at = Instant::now();
        renderer.follow(&mut client);
        if settled.is_none() && renderer.is_settled() {
            settled = Some(since_first);
        }
        if client.is_answered() {
            let questions = renderer.ask(&client);
            client.ask(questions);
        }
        renderer.prepare_map(&client);
        took.update = at.elapsed();

        let at = Instant::now();
        let camera = renderer.camera(&client, client.between(), true);
        renderer.show(&view, &camera, &client, Some(&Screen::Playing), &Chat::default());
        submitted.push_back(renderer.queue().submit([]));
        took.draw = at.elapsed();

        // Like a window that has no picture left to draw into.
        let at = Instant::now();
        if submitted.len() >= QUEUED {
            let submission_index = submitted.pop_front();
            let wait = wgpu::PollType::Wait { submission_index, timeout: None };
            device.poll(wait).expect("the GPU failed");
        }
        took.wait = at.elapsed();
        took.whole = begun.elapsed();

        let now = Instant::now();
        if now > due {
            took.late = now - due;
            // The next time that the screen shows something.
            while due < now {
                due += FRAME;
            }
        }
        frames.push(took);
        std::thread::sleep(due - now);
        due += FRAME;
    }
    let weather = client.weather().at(client.player.pos);
    println!(
        "it's {:.0}°C, and the storm is {:.2} strong, and the rain {:.2}",
        weather.temperature,
        weather.storm + weather.severity,
        weather.rain
    );
    let mut kinds: HashMap<_, usize> = HashMap::new();
    client.animals.all.iter().for_each(|a| *kinds.entry(a.kind.name()).or_default() += 1);
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
    let kinds: Vec<_> = kinds.iter().map(|(name, count)| format!("{count} {name}")).collect();
    println!("{} animals are near: {}", client.animals.all.len(), kinds.join(", "));
    report(&frames, options.seconds);
    report_worst(&frames);
    There::report(&there);
    println!("everything was there {settled:.1?} s after the first frame; the player went {went:.0} blocks");
    println!("memory: {} now, {} at most", status("VmRSS"), status("VmHWM"));
    let mut threads: Vec<_> = busy_threads()
        .into_iter()
        .map(|(id, (name, ticks))| (ticks - busy.get(&id).map_or(0, |b: &(String, u64)| b.1), name))
        .collect();
    threads.sort_by_key(|t| std::cmp::Reverse(t.0));
    let shown = threads.iter().take(12).filter(|t| t.0 > 0);
    let shown: Vec<_> = shown.map(|(ticks, name)| format!("{name} {:.0}%", *ticks as f32 / options.seconds)).collect();
    println!("threads, of one core: {}", shown.join(", "));
    drop(client);
    let _ = std::fs::remove_file(file);
}

/// Save the world to play, so that nothing is played that's kept, and it saves itself like any other.
fn prepare(options: &Options, file: &Path) {
    let mut sim = match &options.save {
        Some(save) => worlds::read(save, LOAD_RADIUS).expect("couldn't load the world"),
        None => Sim::new(options.seed, LOAD_RADIUS),
    };
    if let Some(hour) = options.hour {
        sim.time = hour / 24.0 * DAY;
    }
    if options.storm || options.rain {
        let has_come = |sim: &Sim| {
            let weather = sim.weather().at(sim.player.pos);
            if options.storm { weather.severity > 0.5 } else { weather.rain > 0.9 }
        };
        while !has_come(&sim) {
            sim.time += DAY / 96.0;
        }
    }
    if options.known {
        sim.world.see_far(FAR_VIEW / SIZE);
        sim.finish_far_view();
    }
    sim.rules.cheats |= options.flies.is_some();
    let begun = Instant::now();
    Saver::new(file.into(), None).finish(&mut sim).expect("couldn't save the world");
    let size = std::fs::metadata(file).map_or(0, |file| file.len() >> 20);
    println!("saved in {:.1} s, as {size} MB", begun.elapsed().as_secs_f32());
}

fn report(frames: &[Took], seconds: f32) {
    let late = frames.iter().filter(|f| !f.late.is_zero()).count();
    println!(
        "{} frames in {seconds:.0} s: {:.1} per second, {late} late ({:.1}%)",
        frames.len(),
        frames.len() as f32 / seconds,
        late as f32 / frames.len() as f32 * 100.0
    );
    println!("{:>8} {:>7} {:>7} {:>7} {:>7}  ms", "", "median", "95%", "99%", "most");
    let parts: [(&str, fn(&Took) -> Duration); 5] = [
        ("client", |f| f.client),
        ("update", |f| f.update),
        ("draw", |f| f.draw),
        ("GPU wait", |f| f.wait),
        ("whole", |f| f.whole),
    ];
    for (name, part) in parts {
        let mut times: Vec<_> = frames.iter().map(part).collect();
        times.sort();
        let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize].as_secs_f32() * 1000.0;
        println!("{name:>8} {:>7.1} {:>7.1} {:>7.1} {:>7.1}", at(0.5), at(0.95), at(0.99), at(1.0));
    }
}

/// Tell of the frames that took the longest.
fn report_worst(frames: &[Took]) {
    let mut worst: Vec<_> = frames.iter().enumerate().collect();
    worst.sort_by_key(|(_, f)| std::cmp::Reverse(f.whole));
    for (i, f) in worst.into_iter().take(8) {
        let [client, update, draw, wait] = [f.client, f.update, f.draw, f.wait].map(|part| part.as_secs_f32() * 1000.0);
        println!("frame {i}: client {client:.1}, update {update:.1}, draw {draw:.1}, GPU wait {wait:.1} ms");
    }
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(0, usize::from)
}

/// Something that Linux tells about this program.
fn status(name: &str) -> String {
    let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let found = text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':'));
    found.map_or("unknown".into(), |value| value.trim().into())
}

/// The threads there are, by number: their names, and how many hundredths of a second each has run for.
fn busy_threads() -> HashMap<String, (String, u64)> {
    let Ok(threads) = std::fs::read_dir("/proc/self/task") else { return HashMap::new() };
    threads
        .filter_map(|thread| {
            let thread = thread.ok()?;
            let text = std::fs::read_to_string(thread.path().join("stat")).ok()?;
            let (start, rest) = text.rsplit_once(") ")?;
            let name = start.split_once('(')?.1.to_owned();
            let rest: Vec<_> = rest.split(' ').collect();
            let ticks = rest.get(11)?.parse::<u64>().ok()? + rest.get(12)?.parse::<u64>().ok()?;
            Some((thread.file_name().into_string().ok()?, (name, ticks)))
        })
        .collect()
}
