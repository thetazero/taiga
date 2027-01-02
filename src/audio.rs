//! Plays what there is to hear in the sim, if there's something to play it on.

use crate::SEED;
use crate::mixer::{
    FIRE_REACH, FIRES, GAP_REACH, Message, Mixer, Play, STORM_REACH, Scene, Source, WATER_REACH, WATERS,
};
use crate::sounds::{Library, RATE, Random, VARIANTS, is_composed, loudness, make};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use glam::{IVec3, Vec2, Vec3};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};
use taiga_say::say;
use taiga_sim::animals::Kind;
use taiga_sim::depths::{self, System};
use taiga_sim::hearing::{Hearing, Way};
use taiga_sim::news::{Answer, Question};
use taiga_sim::overview::Progress;
use taiga_sim::places::Places;
use taiga_sim::torus::{near, off};
use taiga_sim::{Block, DAY, Flat, Input, Material, Noise, Point, Sim, Sound, TICK, TICK_RATE, climate};

/// How many messages may wait. If nothing plays them anymore, more are dropped.
const MESSAGES: usize = 256;
/// And how many songs, until they're composed.
const SONGS: usize = 16;
/// How far to each side gusts are heard from, in blocks.
const GUST_APART: f32 = 10.0;
/// Ticks between looking for running water.
const WATER_TICKS: u32 = 20;
/// How many ticks it takes to look how sounds get to the player, so that none takes long. They don't get far in that time.
const HEARING_TICKS: u32 = 6;
/// How long those that are composed are at most, about, in ticks.
const LONGEST: u32 = 10 * TICK_RATE as u32;

pub struct Audio {
    library: Library,
    listener: Listener,
    waters: Waters,
    until_water: u32,
    /// Nothing if there's nothing to play it on.
    output: Option<(cpal::Stream, SyncSender<Message>)>,
    /// The second that the drum last beat for, before a server opens.
    beat: Option<u64>,
    /// Composes what birds sing, which takes too long to do between two frames.
    composer: Option<SyncSender<Heard>>,
}

/// Something that's heard from now on.
struct Heard {
    id: u32,
    sound: Sound,
    variant: usize,
    way: Way,
    gain: f32,
    reach: f32,
    pitch: f32,
}

impl Heard {
    fn play(&self, samples: Arc<[f32]>) -> Message {
        let Self { id, way, gain, reach, pitch, .. } = *self;
        Message::Play(Play { id, samples, way, gain, reach, pitch })
    }
}

/// Where water runs, and how loud: up to 1.
type Waters = Vec<(IVec3, f32)>;

/// One that may still be playing.
struct Playing {
    id: u32,
    at: Point,
    reach: f32,
    /// How long it still may, in ticks.
    left: u32,
}

/// Works out how what there is to hear gets to the player.
struct Listener {
    random: Random,
    /// Not known before the first tick.
    hearing: Option<Hearing>,
    /// The one that comes after it, which isn't done.
    next: Hearing,
    scene: Scene,
    playing: Vec<Playing>,
    /// How many sounds there were.
    count: u32,
}

impl Listener {
    fn new() -> Self {
        Self {
            random: Random::new(1),
            hearing: None,
            next: Hearing::begin(Point::ZERO),
            scene: Scene::default(),
            playing: Vec::new(),
            count: 0,
        }
    }

    /// After each tick. Returns what began to sound in it. `change` gets how what still sounds is heard from now on.
    fn listen(&mut self, sim: &Sim, library: &Library, waters: &Waters, mut change: impl FnMut(Message)) -> Vec<Heard> {
        self.playing.iter_mut().for_each(|playing| playing.left -= 1);
        self.playing.retain(|playing| playing.left > 0);
        let ears = sim.entities.me.player.eye(1.0);
        let is_of_use = self.next.is_near(ears);
        let (hearing, is_new) = match self.hearing.take().filter(|old| is_of_use && old.is_near(ears)) {
            Some(_) if self.next.go_on(&sim.world, HEARING_TICKS as usize) => {
                (std::mem::replace(&mut self.next, Hearing::begin(ears)), true)
            }
            Some(old) => (old, false),
            None => {
                self.next = Hearing::begin(ears);
                (Hearing::new(&sim.world, ears), true)
            }
        };
        if is_new {
            self.scene = scene(sim, &hearing, waters);
        }
        // Each in one of the ticks.
        for &Playing { id, at, reach, left } in &self.playing {
            if left.is_multiple_of(HEARING_TICKS) {
                change(Message::Way(id, way(sim, &hearing, at, reach)));
            }
        }
        let heard = self.noises(sim, library, &hearing);
        self.hearing = Some(hearing);
        heard
    }

    /// What's heard all the time, from where the player is now.
    fn scene(&self, sim: &Sim, volume: f32) -> Scene {
        Scene { ears: sim.entities.me.player.eye(1.0).raw(), yaw: sim.entities.me.player.yaw, volume, ..self.scene }
    }

    /// What made a sound in the last tick and is close enough.
    fn noises(&mut self, sim: &Sim, library: &Library, hearing: &Hearing) -> Vec<Heard> {
        let ears = sim.entities.me.player.eye(1.0);
        let mut all = Vec::new();
        for noise in &sim.noises {
            let (gain, reach) = loudness(noise.sound);
            if noise.at.distance(ears) >= reach {
                continue;
            }
            self.count = self.count.wrapping_add(1);
            let variant = self.random.between(0.0, 10_000.0) as usize;
            // Birds have a voice of their own.
            let (pitch, left) = if is_composed(noise.sound) {
                (1.0, LONGEST)
            } else {
                let pitch = self.random.between(0.93, 1.07);
                let seconds = library.get(noise.sound, variant).len() as f32 / RATE / pitch;
                (pitch, (seconds / TICK).ceil() as u32)
            };
            self.playing.push(Playing { id: self.count, at: noise.at, reach, left });
            all.push(Heard {
                id: self.count,
                sound: noise.sound,
                variant,
                way: way(sim, hearing, noise.at, reach),
                gain: gain * noise.loud * self.random.between(0.85, 1.0),
                reach,
                pitch,
            });
        }
        all
    }
}

/// How something's heard. If it can't be now, it may be later, as when a door opens.
fn way(sim: &Sim, hearing: &Hearing, at: Point, reach: f32) -> Way {
    let nothing = Way { left: [0.0; 2], ..Way::straight(at.near(sim.entities.me.player.eye(1.0))) };
    hearing.way(&sim.world, at, reach).unwrap_or(nothing)
}

/// Something that's as loud wherever the player is, or goes.
fn all_around(samples: Arc<[f32]>, gain: f32) -> Message {
    Message::Play(Play { id: 0, samples, way: Way::straight(Vec3::ZERO), gain, reach: f32::INFINITY, pitch: 1.0 })
}

/// Returns where to send what's to be composed and then played.
fn compose(to: SyncSender<Message>) -> SyncSender<Heard> {
    let (sender, receiver) = sync_channel::<Heard>(SONGS);
    taiga_sim::background::spawn("composer", move || {
        for heard in receiver {
            let samples = make(heard.sound, heard.variant).into();
            let _ = to.try_send(heard.play(samples));
        }
    });
    sender
}

impl Audio {
    pub fn new() -> Self {
        let silent = Self::silent();
        let output = open(&silent.library).inspect_err(|error| say!("No sound: {error}")).ok();
        let composer = output.as_ref().map(|(_, messages)| compose(messages.clone()));
        Self { output, composer, ..silent }
    }

    /// Plays nothing, as when there's nothing to play it on.
    pub fn silent() -> Self {
        Self::of(Library::new())
    }

    /// The same, with these sounds.
    pub fn of(library: Library) -> Self {
        Self {
            library,
            listener: Listener::new(),
            waters: Waters::new(),
            until_water: 0,
            output: None,
            beat: None,
            composer: None,
        }
    }

    fn tell(&self, message: Message) {
        if let Some((_, messages)) = &self.output {
            // If there are too many, it's not missed.
            let _ = messages.try_send(message);
        }
    }

    /// After each tick: play what made a sound.
    pub fn play(&mut self, sim: &Sim) {
        self.until_water = self.until_water.saturating_sub(1);
        let mut changes = Vec::new();
        for heard in self.listener.listen(sim, &self.library, &self.waters, |change| changes.push(change)) {
            if !is_composed(heard.sound) {
                self.tell(heard.play(self.library.get(heard.sound, heard.variant)));
            } else if let Some(composer) = &self.composer {
                let _ = composer.try_send(heard);
            }
        }
        changes.into_iter().for_each(|change| self.tell(change));
    }

    /// What the player's own game makes, right at their ears: how loud, next to how loud each usually is, and how high.
    pub fn sound(&mut self, all: impl IntoIterator<Item = (Sound, f32, f32)>) {
        for (sound, loud, pitch) in all {
            let variant = self.listener.random.between(0.0, 10_000.0) as usize;
            let samples = self.library.get(sound, variant);
            if let Message::Play(play) = all_around(samples, loudness(sound).0 * loud) {
                self.tell(Message::Play(Play { pitch, ..play }));
            }
        }
    }

    /// The player is in another world now.
    pub fn enter(&mut self) {
        self.listener = Listener { count: self.listener.count, ..Listener::new() };
        self.waters.clear();
    }

    /// What to ask the server now, if anything.
    pub fn ask(&mut self) -> Option<Question> {
        let is_due = self.until_water == 0;
        is_due.then(|| {
            self.until_water = WATER_TICKS;
            Question::RunningWater
        })
    }

    pub fn learn(&mut self, answer: &Answer, sim: &Sim) {
        if let Answer::RunningWater(all) = answer {
            self.waters =
                all.iter().copied().filter(|w| distance(w.0, sim.entities.me.player.eye(1.0)) < WATER_REACH).collect();
        }
    }

    /// Each frame while the player waits for a server that opens after this long: a drum beats the last seconds, and the wind
    /// rises.
    pub fn count_down(&mut self, left: Duration, volume: f32) {
        let seconds = left.as_secs_f32().ceil() as u64;
        if beats(self.beat, seconds) {
            let gain = 0.5 + 0.5 * rises(left);
            self.tell(all_around(self.library.drum.clone(), gain));
        }
        self.beat = (seconds <= LAST).then_some(self.beat.map_or(seconds, |last| last.min(seconds)));
        let wind = rises(left);
        self.tell(Message::Scene(Scene { wind: 1.8 * wind, gust: [wind; 2], volume, ..Scene::default() }));
    }

    /// It opens: a wolf howls.
    pub fn open(&mut self) {
        self.beat = None;
        self.tell(all_around(self.library.get(Sound::Howl, 0), 1.0));
    }

    /// Each frame after that, while the world loads: only what's still heard of it.
    pub fn after_opening(&self, volume: f32) {
        self.tell(Message::Scene(Scene { volume, ..Scene::default() }));
    }

    /// Each frame.
    pub fn update(&self, sim: &Sim, volume: f32) {
        self.tell(Message::Scene(self.listener.scene(sim, volume)));
    }
}

/// How long before a server opens it's more than a timer, in seconds.
pub const LAST: u64 = 10;
/// How long after that is heard, until the world that it opened is.
pub const AFTER: Duration = Duration::from_secs(5);

/// Whether the drum beats now, if there are so many seconds left, and it last beat for that one.
fn beats(last: Option<u64>, left: u64) -> bool {
    (1..=LAST).contains(&left) && last.is_none_or(|last| left < last)
}

/// How hard the wind blows this long before a server opens, 0 to 1.
fn rises(left: Duration) -> f32 {
    (1.0 - left.as_secs_f32() / LAST as f32).max(0.0)
}

fn distance(p: IVec3, ears: Point) -> f32 {
    ears.distance(p.as_vec3() + 0.5)
}

/// The nearest of what can be heard, if there are more: where they are, how loud, and how fast they play.
fn nearest<const N: usize>(
    mut all: Vec<(IVec3, f32, f32)>,
    ears: Point,
    way: impl Fn(Point) -> Option<Way>,
) -> [Option<Source>; N] {
    all.sort_by(|a, b| distance(a.0, ears).total_cmp(&distance(b.0, ears)));
    let here = ears.floor().as_ivec3();
    let mut heard = all.into_iter().filter_map(|(p, loud, pitch)| {
        let at = near(p, here);
        Some(Source { at, way: way(Point::from(at.as_vec3() + 0.5))?, loud, pitch })
    });
    std::array::from_fn(|_| heard.next())
}

fn scene(sim: &Sim, hearing: &Hearing, waters: &Waters) -> Scene {
    let ears = sim.entities.me.player.eye(1.0);
    // A fire that's blown on roars and crackles faster.
    let fires = sim.fires.keys().map(|&p| (p, sim.flames(p) * (1.0 + 1.5 * sim.blown(p))));
    let fires = fires.filter(|f| distance(f.0, ears) < FIRE_REACH && f.1 > 0.0);
    let fires = fires.map(|(p, loud)| (p, loud, loud.max(1.0).powf(0.3))).collect();
    let waters = waters.iter().map(|&(p, loud)| (p, loud, 1.0)).collect();
    let way = |reach| move |at| hearing.way(&sim.world, at, reach);
    let weather = sim.weather().at(sim.entities.me.player.pos);
    let (sin, cos) = sim.entities.me.player.yaw.sin_cos();
    let right = Vec3::new(cos, 0.0, sin) * GUST_APART;
    Scene {
        wind: weather.wind,
        gust: [-right, right].map(|side| sim.weather().gust_part(ears + side)),
        rain: weather.rain,
        outside: hearing.outside(STORM_REACH),
        echo: hearing.echo(),
        fires: nearest(fires, ears, way(FIRE_REACH)),
        waters: nearest(waters, ears, way(WATER_REACH)),
        gaps: nearest(gaps(sim, ears), ears, way(GAP_REACH)),
        ..Scene::default()
    }
}

/// The gaps in the walls of rooms that the wind whistles in. What's next to each other is one gap: the bigger it is, the
/// lower it sounds, and the less.
fn gaps(sim: &Sim, ears: Point) -> Vec<(IVec3, f32, f32)> {
    let weather = sim.weather();
    let mut found = Vec::new();
    for room in sim.world.rooms() {
        let mut left: Vec<_> = room.holes.iter().map(|&(p, side)| p + side).collect();
        while let Some(first) = left.pop() {
            let mut gap = vec![first];
            let mut i = 0;
            while i < gap.len() {
                let here = gap[i];
                gap.extend(left.extract_if(.., |p| (*p - here).abs().element_sum() <= 1));
                i += 1;
            }
            let nearest = gap.iter().copied().min_by(|&a, &b| distance(a, ears).total_cmp(&distance(b, ears)));
            let at = near(nearest.unwrap_or(first), ears.floor().as_ivec3());
            let (wide, blowing) = ((gap.len() as f32).sqrt(), weather.blowing(at.as_vec3()));
            // It takes some wind.
            let loud = ((blowing - 0.25) / 1.75).clamp(0.0, 1.0) / wide;
            if loud > 0.0 && distance(at, ears) < GAP_REACH {
                found.push((at, loud, (0.7 + 0.35 * blowing.min(2.5)) / wide));
            }
        }
    }
    found
}

fn open(library: &Library) -> Result<(cpal::Stream, SyncSender<Message>), String> {
    let device = cpal::default_host().default_output_device().ok_or("there's no device for it")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let (sender, receiver) = sync_channel(MESSAGES);
    let format = config.sample_format();
    let config: StreamConfig = config.into();
    let mixer = Mixer::of(config.sample_rate as f32, library);
    let stream = match format {
        SampleFormat::F32 => start::<f32>(&device, config, mixer, receiver),
        SampleFormat::F64 => start::<f64>(&device, config, mixer, receiver),
        SampleFormat::I8 => start::<i8>(&device, config, mixer, receiver),
        SampleFormat::I16 => start::<i16>(&device, config, mixer, receiver),
        SampleFormat::I24 => start::<cpal::I24>(&device, config, mixer, receiver),
        SampleFormat::I32 => start::<i32>(&device, config, mixer, receiver),
        SampleFormat::U8 => start::<u8>(&device, config, mixer, receiver),
        SampleFormat::U16 => start::<u16>(&device, config, mixer, receiver),
        SampleFormat::U32 => start::<u32>(&device, config, mixer, receiver),
        _ => return Err(format!("the device wants {format}")),
    };
    Ok((stream.map_err(|e| e.to_string())?, sender))
}

fn start<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut mixer: Mixer,
    messages: Receiver<Message>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        messages.try_iter().for_each(|message| mixer.tell(message));
        for frame in out.chunks_mut(channels) {
            let [left, right] = mixer.frame();
            match frame {
                [only] => *only = T::from_sample((left + right) / 2.0),
                _ => {
                    for (i, sample) in frame.iter_mut().enumerate() {
                        *sample = T::from_sample([left, right].get(i).copied().unwrap_or(0.0));
                    }
                }
            }
        }
    };
    let stream = device.build_output_stream(config, fill, |error| say!("Sound: {error}"), None)?;
    stream.play()?;
    Ok(stream)
}

/// Write every sound to a folder, and a few scenes, to listen to without playing: those with this in their names.
pub fn write_all(folder: &str, named: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let library = Library::new();
    let record = |name: String, frames: &dyn Fn() -> Vec<[f32; 2]>| {
        let is_wanted = name.contains(named);
        if is_wanted { std::fs::write(format!("{folder}/{name}.wav"), wav(&frames())) } else { Ok(()) }
    };
    let save = |name: &str, scene: Scene, seconds: f32, plays: Vec<Play>| {
        if !name.contains(named) {
            return Ok(());
        }
        let mut mixer = Mixer::of(RATE, &library);
        mixer.tell(Message::Scene(scene));
        // Let the wind settle.
        (0..RATE as usize * 4).for_each(|_| _ = mixer.frame());
        plays.into_iter().for_each(|play| mixer.tell(Message::Play(play)));
        let frames: Vec<_> = (0..(seconds * RATE) as usize).map(|_| mixer.frame()).collect();
        std::fs::write(format!("{folder}/{name}.wav"), wav(&frames))
    };
    let calm = Scene { volume: 1.0, ..Scene::default() };
    for sound in crate::sounds::all() {
        let (gain, reach) = loudness(sound);
        let name = match sound {
            Sound::Song(song) => format!("song-{:?}-{}", song.kind, song.who),
            _ => format!("{sound:?}"),
        };
        let name = name.to_lowercase().replace(", ", "-").replace('(', "-").replace(')', "");
        // Songs differ the most.
        let variants = if matches!(sound, Sound::Song(_)) { VARIANTS } else { 1 };
        for i in 0..variants {
            let samples = library.get(sound, i);
            let seconds = samples.len() as f32 / RATE + 0.1;
            let name = if i > 0 { format!("{name}-{}", i + 1) } else { name.clone() };
            save(
                &name,
                calm,
                seconds,
                vec![Play { id: 0, samples, way: Way::straight(Vec3::NEG_Z), gain, reach, pitch: 1.0 }],
            )?;
        }
    }
    let mut fires = [None; FIRES];
    let at = IVec3::new(0, -1, -2);
    let source = Some(Source { at, way: Way::straight(at.as_vec3() + 0.5), loud: 1.0, pitch: 1.0 });
    fires[0] = source;
    let mut waters = [None; WATERS];
    waters[0] = source;
    save("scene-water", Scene { waters, ..calm }, 12.0, vec![])?;
    save("scene-calm", calm, 10.0, vec![])?;
    save("scene-rain", Scene { rain: 1.0, ..calm }, 10.0, vec![])?;
    save("scene-fire", Scene { fires, ..calm }, 12.0, vec![])?;
    record("opening".into(), &|| opening(&library))?;
    record("walk-house".into(), &|| walk_through_house(&library))?;
    record("walk-cave".into(), &|| walk_into_cave(&library, false))?;
    record("walk-hall".into(), &|| walk_into_cave(&library, true))?;
    for (strength, wind) in [("mild", 0.9..1.2), ("worst", 1.8..9.0)] {
        for indoors in [false, true] {
            let place = if indoors { "indoors" } else { "outdoors" };
            record(format!("storm-{strength}-{place}"), &|| storm(&library, wind.clone(), indoors))?;
        }
    }
    // At sunrise in spring, at noon in summer, and in winter.
    let [dawn, noon, winter] = [23.0 + 5.9 / 24.0, 1.5, 15.0 + 9.0 / 24.0].map(|day| day * DAY);
    for (name, kind, time, walks) in [
        ("dawn-birches", Kind::Warbler, dawn, false),
        ("dawn-pines", Kind::Chaffinch, dawn, false),
        ("dawn-spruces", Kind::Robin, dawn, false),
        ("noon", Kind::Chaffinch, noon, false),
        ("winter", Kind::GreatTit, winter, false),
        ("running-through", Kind::Robin, dawn, true),
    ] {
        record(format!("woods-{name}"), &|| woods(&library, kind, time, walks))?;
    }
    Ok(())
}

/// The last seconds before a server opens, and what comes after.
fn opening(library: &Library) -> Vec<[f32; 2]> {
    let (to, messages) = sync_channel(MESSAGES);
    let mut mixer = Mixer::of(RATE, library);
    let mut last = None;
    let (frame, before) = (1.0 / 60.0, LAST as f32 + 2.0);
    let mut out = Vec::new();
    for i in 0..((before + AFTER.as_secs_f32()) / frame) as usize {
        let left = before - i as f32 * frame;
        let wind = if left > 0.0 { rises(Duration::from_secs_f32(left)) } else { 0.0 };
        let _ = to.send(Message::Scene(Scene { wind: 1.8 * wind, gust: [wind; 2], volume: 1.0, ..Scene::default() }));
        let seconds = left.max(0.0).ceil() as u64;
        if beats(last, seconds) {
            let _ = to.send(all_around(library.drum.clone(), 0.5 + 0.5 * wind));
        }
        if left <= 0.0 && left > -frame {
            let _ = to.send(all_around(library.get(Sound::Howl, 0), 1.0));
        }
        last = (seconds <= LAST).then_some(seconds);
        messages.try_iter().for_each(|message| mixer.tell(message));
        out.extend((0..(frame * RATE) as usize).map(|_| mixer.frame()));
    }
    out
}

/// How long storms are listened to, in seconds.
const STORM: f32 = 40.0;

/// Have a tick go by in which nothing happens to the player.
fn calmly(sim: &mut Sim) {
    sim.heal();
    sim.tick(&Input::default());
}

/// Have the land around the player load, and make it storm there, with wind about this strong, for as long as it's listened
/// to.
fn stormy(sim: &mut Sim, wind: Range<f32>) {
    let here = sim.entities.me.player.pos;
    let mut times = (0..).map(|i| climate::WINTER + f64::from(i) * 20.0).take_while(|&t| t < climate::SPRING);
    let blows = |t: f64| wind.contains(&taiga_sim::Weather::new(sim.world.seed(), t).at(here).wind);
    sim.time = times.find(|&t| [0.0, 30.0, 60.0].iter().all(|s| blows(t + s))).expect("there are such storms");
    sim.animals.spawning = false;
    while !sim.world.is_settled() {
        calmly(sim);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Build a house of planks with an open door to the west, a fire, and a hole in the roof for its smoke. Returns the middle of
/// its floor.
fn house(sim: &mut Sim) -> IVec3 {
    let floor = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Y;
    for (x, y, z) in (0..6 * 5 * 6).map(|i| (i / 30, i / 6 % 5, i % 6)) {
        let is_inside = (1..5).contains(&x) && (1..4).contains(&y) && (1..5).contains(&z);
        sim.world.set(floor + IVec3::new(x - 2, y, z - 2), if is_inside { Block::Air } else { Block::Planks });
    }
    set_door(sim, floor, [Block::OpenDoor, Block::OpenDoorTop]);
    sim.world.set(floor + IVec3::new(2, 4, 2), Block::Air);
    let fire = floor + IVec3::new(2, 1, 2);
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 300.0);
    floor
}

fn set_door(sim: &mut Sim, floor: IVec3, halves: [Block; 2]) {
    for (y, half) in (1..).zip(halves) {
        sim.world.set(floor + IVec3::new(-2, y, 0), half);
    }
}

/// Where someone's feet are who stands in a cell.
fn standing(cell: IVec3) -> Vec3 {
    cell.as_vec3() + Vec3::new(0.5, 0.01, 0.5)
}

/// What's heard in a storm in the forest, with wind about this strong. There's a house: with an open door as heard from
/// outdoors; or from inside, with a closed one.
fn storm(library: &Library, wind: Range<f32>, indoors: bool) -> Vec<[f32; 2]> {
    let mut sim = Sim::new(SEED, 4);
    stormy(&mut sim, wind);
    let floor = house(&mut sim);
    if indoors {
        set_door(&mut sim, floor, [Block::Door, Block::DoorTop]);
        sim.entities.me.player.pos = standing(floor + IVec3::Y).into();
    } else {
        sim.entities.me.player.pos = sim.world.prepare(floor.x - 9, floor.z + 3);
    }
    record(library, &mut sim, 5.0, STORM, |sim, _| calmly(sim))
}

/// How fast someone walks who's listened to, in blocks per second, and how far they get with a step.
const WALKS: f32 = 3.0;
const STEPS: f32 = 1.9;

/// Have the player be so far along a way, looking on along it, as each tick goes by. Their steps are heard.
fn walk_on(sim: &mut Sim, way: &[IVec3], blocks: f32) {
    calmly(sim);
    let at = |blocks: f32| {
        let along = blocks.clamp(0.0, (way.len() - 1) as f32);
        let i = along as usize;
        standing(way[i]).lerp(standing(way[(i + 1).min(way.len() - 1)]), along.fract())
    };
    let (feet, ahead) = (at(blocks), at(blocks + 3.0) - at(blocks));
    sim.entities.me.player.pos = feet.into();
    sim.entities.me.player.velocity = Vec3::ZERO;
    if ahead.length() > 0.5 {
        let turn = (ahead.x.atan2(-ahead.z) - sim.entities.me.player.yaw).sin();
        sim.entities.me.player.yaw += turn * 0.05;
    }
    let steps = |blocks: f32| (blocks.clamp(0.0, (way.len() - 1) as f32) / STEPS) as i32;
    if steps(blocks) > steps(blocks - WALKS * TICK) {
        let ground = sim.world.at(way[blocks as usize] - IVec3::Y).and_then(Material::of);
        noise(sim, Sound::Step(ground.unwrap_or(Material::Earth)), feet);
    }
}

fn noise(sim: &mut Sim, sound: Sound, at: impl Into<Point>) {
    sim.noises.push(Noise::new(sound, at, 1.0));
}

/// Someone comes to a house in the worst storm, goes in, closes the door after them, and later opens it again.
fn walk_through_house(library: &Library) -> Vec<[f32; 2]> {
    let mut sim = Sim::new(SEED, 4);
    stormy(&mut sim, 1.8..9.0);
    let floor = house(&mut sim);
    let way: Vec<_> = (-10..=0).map(|x| floor + IVec3::new(x, 1, 0)).collect();
    // Nothing's in their way.
    way.iter()
        .flat_map(|&p| [p, p + IVec3::Y])
        .filter(|p| p.x < floor.x - 2)
        .for_each(|p| sim.world.set(p, Block::Air));
    let second = |s: f32| (s / TICK) as i32;
    record(library, &mut sim, 5.0, STORM, move |sim, tick| {
        walk_on(sim, &way, (tick as f32 * TICK - 6.0) * WALKS);
        let halves = if tick == second(14.0) {
            [Block::Door, Block::DoorTop]
        } else if tick == second(30.0) {
            [Block::OpenDoor, Block::OpenDoorTop]
        } else {
            return;
        };
        set_door(sim, floor, halves);
        noise(sim, Sound::Door, (floor + IVec3::new(-2, 1, 0)).as_vec3() + 0.5);
    })
}

/// Someone goes into a deep cave from the worst storm, or down there into its first hall. They dig, and hear a bear growl
/// where they came from.
fn walk_into_cave(library: &Library, in_hall: bool) -> Vec<[f32; 2]> {
    let systems = depths::near(SEED, -4000, -4000, 8000);
    let hall = |s: &System| s.hall_middles.iter().copied().min_by_key(|h| off(*h, s.mouth).length_squared());
    let nearest = systems.iter().filter_map(|s| Some((s.mouth, hall(s)?)));
    let (mouth, hall) = nearest.min_by_key(|(mouth, hall)| off(*hall, *mouth).length_squared()).expect("there's one");
    let mut sim = Sim::new(SEED, 8);
    sim.entities.me.player.pos = sim.world.prepare(mouth.x, mouth.z);
    stormy(&mut sim, 1.8..9.0);
    let mut way = way_down(&sim, mouth, hall);
    println!("{} blocks from {mouth} down to {hall}", way.len());
    if in_hall {
        way.drain(..way.len() - 40)
    } else {
        way.drain(way.len().min(100)..)
    };
    let walk = way.len() as f32 / WALKS;
    let second = |s: f32| (s / TICK) as i32;
    let bear = way[way.len() - 18].as_vec3() + 0.5;
    record(library, &mut sim, 5.0, walk + 17.0, move |sim, tick| {
        walk_on(sim, &way, (tick as f32 * TICK - 5.0) * WALKS);
        let there = tick - second(5.0 + walk);
        if [2.0, 2.6, 3.2, 3.8].map(second).contains(&there) {
            noise(sim, Sound::Dig(Material::Stone), sim.entities.me.player.pos + Vec3::new(1.0, 1.0, 0.5));
        }
        if there == second(8.0) {
            noise(sim, Sound::BearGrowl, bear);
        }
    })
}

/// The shortest way for someone who walks.
fn way_down(sim: &Sim, from: IVec3, to: IVec3) -> Vec<IVec3> {
    let is_free = |p: IVec3| sim.world.at(p).is_some_and(|b| !b.is_solid());
    let stands = |p: IVec3| is_free(p) && is_free(p + IVec3::Y) && !is_free(p - IVec3::Y);
    let on_ground =
        |p: IVec3| (-4..=4).map(|y| p + IVec3::Y * y).filter(|&p| stands(p)).min_by_key(|q| (q.y - p.y).abs());
    let (from, to) = (on_ground(from).expect("it's loaded"), on_ground(to).expect("it's loaded"));
    let mut came_from = Places::default();
    came_from.insert(to, to);
    let mut next = std::collections::VecDeque::from([to]);
    while let Some(p) = next.pop_front().filter(|&p| p != from) {
        for (y, way) in (-2..=2).flat_map(|y| taiga_sim::FLAT_SIDES.map(|way| (y, way))) {
            let there = p + way + IVec3::Y * y;
            if stands(there) && !came_from.contains_key(&there) {
                came_from.insert(there, p);
                next.push_back(there);
            }
        }
    }
    let mut way = vec![from];
    while let Some(&p) = way.last().and_then(|p| came_from.get(p)).filter(|_| way.last() != Some(&to)) {
        way.push(p);
    }
    way
}

/// What's heard for so many seconds, after so many for everything to get going. `go_on` has a tick go by: those that are
/// heard are counted from 0.
fn record(
    library: &Library,
    sim: &mut Sim,
    before: f32,
    seconds: f32,
    mut go_on: impl FnMut(&mut Sim, i32),
) -> Vec<[f32; 2]> {
    let mut mixer = Mixer::of(RATE, library);
    let mut listener = Listener::new();
    let (mut took, mut mixing) = (Vec::new(), Duration::ZERO);
    let mut frames = Vec::new();
    for tick in -(before / TICK) as i32..(seconds / TICK) as i32 {
        go_on(sim, tick);
        let mut waters = sim.world.running_water(sim.entities.me.player.pos);
        waters.retain(|w| distance(w.0, sim.entities.me.player.eye(1.0)) < WATER_REACH);
        let start = Instant::now();
        let all = listener.listen(sim, library, &waters, |change| mixer.tell(change));
        took.push(start.elapsed());
        for heard in all {
            mixer.tell(heard.play(library.get(heard.sound, heard.variant)));
        }
        mixer.tell(Message::Scene(listener.scene(sim, 1.0)));
        let start = Instant::now();
        let heard: Vec<_> = (0..(RATE * TICK) as usize).map(|_| mixer.frame()).collect();
        mixing += start.elapsed();
        if tick >= 0 {
            frames.extend(heard);
        }
    }
    let (all, longest) = (took.iter().sum::<Duration>(), took.iter().max().copied().unwrap_or_default());
    let share = |time: Duration| 100.0 * time.as_secs_f32() / (took.len() as f32 * TICK);
    println!(
        "listening took {:.2}% of a core, and {longest:.2?} in the longest tick; mixing took {:.2}%",
        share(all),
        share(mixing)
    );
    frames
}

/// How long woods are listened to, in seconds.
const WOODS: f32 = 60.0;

/// What's heard where most birds of a kind are, at a time. The player stands still, or walks and then stands.
fn woods(library: &Library, kind: Kind, time: f64, walks: bool) -> Vec<[f32; 2]> {
    let mut sim = Sim::new(SEED, 5);
    sim.time = time;
    sim.entities.me.player.pos = sim.world.prepare(0, 0);
    let go_on = |sim: &mut Sim, input: &Input| {
        sim.heal();
        sim.tick(input);
    };
    let settle = |sim: &mut Sim| {
        for _ in 0..60 {
            go_on(sim, &Input::default());
        }
        while !sim.world.is_settled() {
            go_on(sim, &Input::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    settle(&mut sim);
    let birds: Vec<_> = sim.entities.animals.iter().filter(|a| a.kind == kind).map(|a| a.pos.xz()).collect();
    let near = |p: &Flat| birds.iter().filter(|b| b.distance(*p) < 60.0).count();
    if let Some(there) = birds.iter().copied().max_by_key(near) {
        sim.entities.me.player.pos = sim.world.prepare(there.x.floor() as i32, there.z.floor() as i32);
    }
    sim.time = time;
    settle(&mut sim);
    let count = |kind| sim.entities.animals.iter().filter(|a| a.kind == kind).count();
    println!("{kind:?}: {:?}", Kind::songbirds().map(|k| (k.name(), count(k))).collect::<Vec<_>>());
    record(library, &mut sim, 20.0, WOODS, |sim, tick| {
        let on = walks && (0..(WOODS / 3.0 / TICK) as i32).contains(&(tick - (10.0 / TICK) as i32));
        let walk = if on { Vec2::Y } else { Vec2::ZERO };
        go_on(sim, &Input { walk, run: on, jump: on, ..Default::default() });
    })
}

fn wav(frames: &[[f32; 2]]) -> Vec<u8> {
    let size = frames.len() as u32 * 4;
    let rate = RATE as u32;
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    // Uncompressed, in stereo.
    out.extend([1u16, 2].map(u16::to_le_bytes).concat());
    out.extend([rate, rate * 4].map(u32::to_le_bytes).concat());
    out.extend([4u16, 16].map(u16::to_le_bytes).concat());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for x in frames.iter().flatten() {
        out.extend(((x * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drum_beats_once_for_each_of_the_last_seconds() {
        let mut last = None;
        let mut beaten = Vec::new();
        // What a server says may come a bit late, so that a second seems to be there again.
        for left in [12, 11, 10, 10, 9, 10, 9, 8, 0] {
            if beats(last, left) {
                beaten.push(left);
            }
            last = (left <= LAST).then_some(last.map_or(left, |last: u64| last.min(left)));
        }
        assert_eq!(beaten, [10, 9, 8]);
        let rises = [60, 10, 5, 0].map(|left| rises(Duration::from_secs(left)));
        assert_eq!(rises, [0.0, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn what_cannot_be_heard_takes_no_place_of_what_can() {
        let ears = Point::from(Vec3::splat(0.5));
        let all = (1..=5).rev().map(|x| (IVec3::X * x, 1.0, 1.0)).collect();
        // The nearest two are behind walls.
        let way = |at: Point| (at.distance(ears) > 2.5).then(|| Way::straight(at.near(ears)));
        let heard: [_; 2] = nearest(all, ears, way);
        assert_eq!(heard.map(|s| s.unwrap().at.x), [3, 4]);
    }

    #[test]
    fn it_listens_anew_where_the_player_is_put() {
        let mut sim = taiga_sim::made::sim(1, 2);
        let (mut listener, library) = (Listener::new(), Library::silent());
        for by in [0.0, 1.0, 20.0] {
            sim.entities.me.player.pos += Vec3::X * by;
            listener.listen(&sim, &library, &Waters::new(), |_| {});
            assert!(listener.hearing.as_ref().is_some_and(|h| h.is_near(sim.entities.me.player.eye(1.0))), "{by}");
        }
    }

    #[test]
    fn it_works_without_a_device() {
        let sim = taiga_sim::made::sim(1, 2);
        let mut audio = Audio::of(Library::silent());
        audio.play(&sim);
        audio.update(&sim, 1.0);

        // It asks for running water now and then, and hears what it's told of.
        assert_eq!(audio.ask(), Some(Question::RunningWater));
        assert_eq!(audio.ask(), None);
        let near = sim.entities.me.player.pos.floor().as_ivec3();
        let answer = Answer::RunningWater(vec![(near + IVec3::X * 9, 0.2), (near, 0.5)]);
        audio.learn(&answer, &sim);
        assert_eq!(audio.waters, [(near + IVec3::X * 9, 0.2), (near, 0.5)]);
        (0..WATER_TICKS).for_each(|_| audio.play(&sim));
        assert_eq!(audio.ask(), Some(Question::RunningWater));
    }
}
