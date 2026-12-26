//! Plays what there is to hear in the sim, if there's something to play it on.

use crate::SEED;
use crate::mixer::{FIRES, GAPS, Message, Mixer, Play, Scene, WATERS};
use crate::sounds::{Library, RATE, Random, VARIANTS, is_composed, loudness, make};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use glam::{IVec3, Vec2, Vec3};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use taiga_sim::animals::Kind;
use taiga_sim::news::{Answer, Question};
use taiga_sim::overview::Progress;
use taiga_sim::torus::near;
use taiga_sim::{Block, DAY, Flat, Input, Point, Sim, Sound, TICK, climate};

/// How many messages may wait. If nothing plays them anymore, more are dropped.
const MESSAGES: usize = 256;
/// And how many songs, until they're composed.
const SONGS: usize = 16;
/// Fires farther than this aren't heard.
const FIRE_REACH: f32 = 16.0;
/// Nor gaps in walls.
const GAP_REACH: f32 = 14.0;
/// How far to each side gusts are heard from, in blocks.
const GUST_APART: f32 = 10.0;
/// Ticks between looking for running water.
const WATER_TICKS: u32 = 20;

pub struct Audio {
    library: Library,
    random: Random,
    waters: [Option<(IVec3, f32)>; WATERS],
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
    sound: Sound,
    variant: usize,
    at: Vec3,
    gain: f32,
    reach: f32,
    pitch: f32,
}

impl Heard {
    fn play(&self, samples: Arc<[f32]>) -> Message {
        let Self { at, gain, reach, pitch, .. } = *self;
        Message::Play(Play { samples, at, gain, reach, pitch })
    }
}

/// Something that's as loud wherever the player is, or goes.
fn all_around(samples: Arc<[f32]>, gain: f32) -> Message {
    Message::Play(Play { samples, at: Vec3::ZERO, gain, reach: f32::INFINITY, pitch: 1.0 })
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
        let output = open(&silent.library).inspect_err(|error| eprintln!("No sound: {error}")).ok();
        let composer = output.as_ref().map(|(_, messages)| compose(messages.clone()));
        Self { output, composer, ..silent }
    }

    /// Plays nothing, as when there's nothing to play it on, which is also what tests want.
    pub fn silent() -> Self {
        Self {
            library: Library::new(),
            random: Random::new(1),
            waters: [None; WATERS],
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
        for heard in noises(sim, &mut self.random) {
            if !is_composed(heard.sound) {
                self.tell(heard.play(self.library.get(heard.sound, heard.variant)));
            } else if let Some(composer) = &self.composer {
                let _ = composer.try_send(heard);
            }
        }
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
            self.waters = nearest(all.clone(), sim.player.eye(1.0));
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
        self.tell(Message::Scene(Scene { waters: self.waters, ..scene(sim, volume) }));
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

/// What made a sound in the last tick and is close enough.
fn noises(sim: &Sim, random: &mut Random) -> Vec<Heard> {
    let ears = sim.player.eye(1.0);
    let mut all = Vec::new();
    for noise in &sim.noises {
        let (gain, reach) = loudness(noise.sound);
        if noise.at.distance(ears) < reach {
            all.push(Heard {
                sound: noise.sound,
                variant: random.between(0.0, 10_000.0) as usize,
                at: noise.at.near(ears),
                gain: gain * noise.loud * random.between(0.85, 1.0),
                reach,
                // Birds have a voice of their own.
                pitch: if is_composed(noise.sound) { 1.0 } else { random.between(0.93, 1.07) },
            });
        }
    }
    all
}

fn distance(p: IVec3, ears: Point) -> f32 {
    ears.distance(p.as_vec3() + 0.5)
}

fn nearest<const N: usize>(mut all: Vec<(IVec3, f32)>, ears: Point) -> [Option<(IVec3, f32)>; N] {
    all.sort_by(|a, b| distance(a.0, ears).total_cmp(&distance(b.0, ears)));
    let here = ears.floor().as_ivec3();
    std::array::from_fn(|i| all.get(i).map(|&(p, loud)| (near(p, here), loud)))
}

fn scene(sim: &Sim, volume: f32) -> Scene {
    let ears = sim.player.eye(1.0);
    let mut near: Vec<_> = sim.fires.keys().map(|&p| (p, sim.flames(p) * (1.0 + 1.5 * sim.blown(p)))).collect();
    near.retain(|f| distance(f.0, ears) < FIRE_REACH && f.1 > 0.0);
    let fires = nearest(near, ears);
    let weather = sim.weather().at(sim.player.pos);
    let (wind, rain, under_roof) = (weather.wind, weather.rain, sim.is_under_roof());
    let indoors = sim.heat.room().is_some();
    let (sin, cos) = sim.player.yaw.sin_cos();
    let right = Vec3::new(cos, 0.0, sin) * GUST_APART;
    let gust = [-right, right].map(|side| sim.weather().gust_part(ears + side));
    let gaps = gaps(sim, ears);
    Scene {
        ears: ears.raw(),
        yaw: sim.player.yaw,
        wind,
        gust,
        gaps,
        indoors,
        rain,
        under_roof,
        fires,
        volume,
        ..Scene::default()
    }
}

/// The gaps in the walls of rooms that the wind whistles in. What's next to each other is one gap: the bigger it is, the
/// lower it sounds, and the less.
fn gaps(sim: &Sim, ears: Point) -> [Option<(IVec3, f32, f32)>; GAPS] {
    let weather = sim.weather();
    let mut found = Vec::new();
    for room in sim.heat.rooms() {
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
    found.sort_by(|a, b| distance(a.0, ears).total_cmp(&distance(b.0, ears)));
    std::array::from_fn(|i| found.get(i).copied())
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
    let stream = device.build_output_stream(config, fill, |error| eprintln!("Sound: {error}"), None)?;
    stream.play()?;
    Ok(stream)
}

/// Write every sound to a folder, and a few scenes, to listen to without playing.
pub fn write_all(folder: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let library = Library::new();
    let save = |name: &str, scene: Scene, seconds: f32, plays: Vec<Play>| {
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
            save(&name, calm, seconds, vec![Play { samples, at: Vec3::NEG_Z, gain, reach, pitch: 1.0 }])?;
        }
    }
    let mut fires = [None; FIRES];
    fires[0] = Some((IVec3::new(0, -1, -2), 1.0));
    let mut waters = [None; WATERS];
    waters[0] = Some((IVec3::new(0, -1, -2), 1.0));
    save("scene-water", Scene { waters, ..calm }, 12.0, vec![])?;
    save("scene-calm", calm, 10.0, vec![])?;
    save("scene-rain", Scene { rain: 1.0, ..calm }, 10.0, vec![])?;
    save("scene-rain-indoors", Scene { rain: 1.0, under_roof: true, ..calm }, 10.0, vec![])?;
    save("scene-fire", Scene { fires, ..calm }, 12.0, vec![])?;
    std::fs::write(format!("{folder}/opening.wav"), wav(&opening(&library)))?;
    for (strength, wind) in [("mild", 0.9..1.2), ("worst", 1.8..9.0)] {
        for indoors in [false, true] {
            let place = if indoors { "indoors" } else { "outdoors" };
            let frames = storm(&library, wind.clone(), indoors);
            std::fs::write(format!("{folder}/storm-{strength}-{place}.wav"), wav(&frames))?;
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
        std::fs::write(format!("{folder}/woods-{name}.wav"), wav(&woods(&library, kind, time, walks)))?;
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

/// What's heard in a storm in the forest, with wind about this strong. There's a house: with an open door as heard from
/// outdoors; or from inside, with a closed one, and a hole in the roof for smoke.
fn storm(library: &Library, wind: Range<f32>, indoors: bool) -> Vec<[f32; 2]> {
    let mut sim = Sim::new(SEED, 4);
    let here = sim.player.pos;
    let mut times = (0..).map(|i| climate::WINTER + f64::from(i) * 20.0).take_while(|&t| t < climate::SPRING);
    let blows = |t: f64| wind.contains(&taiga_sim::Weather::new(SEED, t).at(here).wind);
    // For as long as it's listened to.
    sim.time = times.find(|&t| [0.0, 30.0, 60.0].iter().all(|s| blows(t + s))).expect("there are such storms");
    sim.animals.spawning = false;
    let calmly = |sim: &mut Sim| {
        sim.vitals = taiga_sim::Vitals::default();
        sim.tick(&Input::default());
    };
    while !sim.world.is_settled() {
        calmly(&mut sim);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let floor = sim.player.pos.floor().as_ivec3() - IVec3::Y;
    for (x, y, z) in (0..6 * 5 * 6).map(|i| (i / 30, i / 6 % 5, i % 6)) {
        let is_inside = (1..5).contains(&x) && (1..4).contains(&y) && (1..5).contains(&z);
        sim.world.set(floor + IVec3::new(x - 2, y, z - 2), if is_inside { Block::Air } else { Block::Planks });
    }
    let door = floor + IVec3::new(-2, 1, 0);
    let halves = if indoors { [Block::Door, Block::DoorTop] } else { [Block::OpenDoor, Block::OpenDoorTop] };
    sim.world.set(door, halves[0]);
    sim.world.set(door + IVec3::Y, halves[1]);
    if indoors {
        sim.world.set(floor + IVec3::new(2, 4, 2), Block::Air);
        let fire = floor + IVec3::new(2, 1, 2);
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 300.0);
        sim.player.pos = Point::from((floor + IVec3::Y).as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    } else {
        sim.player.pos = sim.world.prepare(door.x - 7, door.z + 3);
    }
    record(library, &mut sim, 5.0, STORM, |sim, _| calmly(sim))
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
    let mut random = Random::new(1);
    let mut frames = Vec::new();
    for tick in -(before / TICK) as i32..(seconds / TICK) as i32 {
        go_on(sim, tick);
        mixer.tell(Message::Scene(scene(sim, 1.0)));
        hear(&mut mixer, sim, library, &mut random);
        let heard = (0..(RATE * TICK) as usize).map(|_| mixer.frame());
        if tick < 0 { heard.for_each(drop) } else { frames.extend(heard) }
    }
    frames
}

/// Have a mixer play what made a sound in the last tick.
fn hear(mixer: &mut Mixer, sim: &Sim, library: &Library, random: &mut Random) {
    for heard in noises(sim, random) {
        mixer.tell(heard.play(library.get(heard.sound, heard.variant)));
    }
}

/// How long woods are listened to, in seconds.
const WOODS: f32 = 60.0;

/// What's heard where most birds of a kind are, at a time. The player stands still, or walks and then stands.
fn woods(library: &Library, kind: Kind, time: f64, walks: bool) -> Vec<[f32; 2]> {
    let mut sim = Sim::new(SEED, 5);
    sim.time = time;
    sim.player.pos = sim.world.prepare(0, 0);
    let calmly = |sim: &mut Sim, input: &Input| {
        sim.vitals = taiga_sim::Vitals::default();
        sim.tick(input);
    };
    let settle = |sim: &mut Sim| {
        for _ in 0..60 {
            calmly(sim, &Input::default());
        }
        while !sim.world.is_settled() {
            calmly(sim, &Input::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    settle(&mut sim);
    let birds: Vec<_> = sim.animals.all.iter().filter(|a| a.kind == kind).map(|a| a.pos.xz()).collect();
    let near = |p: &Flat| birds.iter().filter(|b| b.distance(*p) < 60.0).count();
    if let Some(there) = birds.iter().copied().max_by_key(near) {
        sim.player.pos = sim.world.prepare(there.x.floor() as i32, there.z.floor() as i32);
    }
    sim.time = time;
    settle(&mut sim);
    let count = |kind| sim.animals.all.iter().filter(|a| a.kind == kind).count();
    println!("{kind:?}: {:?}", Kind::SONGBIRDS.map(|k| (k.name(), count(k))));
    record(library, &mut sim, 20.0, WOODS, |sim, tick| {
        let on = walks && (0..(WOODS / 3.0 / TICK) as i32).contains(&(tick - (10.0 / TICK) as i32));
        let walk = if on { Vec2::Y } else { Vec2::ZERO };
        calmly(sim, &Input { walk, run: on, jump: on, ..Default::default() });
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
    fn it_works_without_a_device() {
        let sim = taiga_sim::made::sim(1, 2);
        let mut audio = Audio::silent();
        audio.play(&sim);
        audio.update(&sim, 1.0);

        // It asks for running water now and then, and hears what it's told of.
        assert_eq!(audio.ask(), Some(Question::RunningWater));
        assert_eq!(audio.ask(), None);
        let near = sim.player.pos.floor().as_ivec3();
        let answer = Answer::RunningWater(vec![(near + IVec3::X * 9, 0.2), (near, 0.5)]);
        audio.learn(&answer, &sim);
        assert_eq!(audio.waters[..2], [Some((near, 0.5)), Some((near + IVec3::X * 9, 0.2))]);
        (0..WATER_TICKS).for_each(|_| audio.play(&sim));
        assert_eq!(audio.ask(), Some(Question::RunningWater));
    }
}
