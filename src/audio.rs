//! Plays what there is to hear in the sim, if there's something to play it on.

use crate::SEED;
use crate::mixer::{FIRES, GAPS, Message, Mixer, Play, Scene, WATERS};
use crate::sounds::{Library, RATE, Random, VARIANTS, loudness};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use glam::{IVec3, Vec3};
use std::ops::Range;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use taiga_sim::news::{Answer, Question};
use taiga_sim::{Block, Input, Sim, Sound, TICK, climate};

/// How many messages may wait. If nothing plays them anymore, more are dropped.
const MESSAGES: usize = 256;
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
}

impl Audio {
    pub fn new() -> Self {
        let library = Library::new();
        let output = open(&library).inspect_err(|error| eprintln!("No sound: {error}")).ok();
        Self { library, random: Random::new(1), waters: [None; WATERS], until_water: 0, output }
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
        for message in noises(sim, &self.library, &mut self.random) {
            self.tell(Message::Play(message));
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

    /// Each frame.
    pub fn update(&self, sim: &Sim, volume: f32) {
        self.tell(Message::Scene(Scene { waters: self.waters, ..scene(sim, volume) }));
    }
}

/// What made a sound in the last tick and is close enough.
fn noises(sim: &Sim, library: &Library, random: &mut Random) -> Vec<Play> {
    let ears = sim.player.eye(1.0);
    let mut plays = Vec::new();
    for noise in &sim.noises {
        let (gain, reach) = loudness(noise.sound);
        if noise.at.distance(ears) < reach {
            plays.push(Play {
                samples: library.get(noise.sound, random.between(0.0, 100.0) as usize),
                at: noise.at,
                gain: gain * noise.loud * random.between(0.85, 1.0),
                reach,
                pitch: random.between(0.93, 1.07),
            });
        }
    }
    plays
}

fn distance(p: IVec3, ears: Vec3) -> f32 {
    (p.as_vec3() + 0.5).distance(ears)
}

fn nearest<const N: usize>(mut all: Vec<(IVec3, f32)>, ears: Vec3) -> [Option<(IVec3, f32)>; N] {
    all.sort_by(|a, b| distance(a.0, ears).total_cmp(&distance(b.0, ears)));
    std::array::from_fn(|i| all.get(i).copied())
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
    Scene { ears, yaw: sim.player.yaw, wind, gust, gaps, indoors, rain, under_roof, fires, volume, ..Scene::default() }
}

/// The gaps in the walls of rooms that the wind whistles in. What's next to each other is one gap: the bigger it is, the
/// lower it sounds, and the less.
fn gaps(sim: &Sim, ears: Vec3) -> [Option<(IVec3, f32, f32)>; GAPS] {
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
            let at = nearest.unwrap_or(first);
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
    let mixer = Mixer::new(config.sample_rate as f32, library.fire.clone(), library.water.clone(), library.gap.clone());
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
        let mut mixer = Mixer::new(RATE, library.fire.clone(), library.water.clone(), library.gap.clone());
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
        let name = format!("{sound:?}").to_lowercase().replace('(', "-").replace(')', "");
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
    for (strength, wind) in [("mild", 0.9..1.2), ("worst", 1.8..9.0)] {
        for indoors in [false, true] {
            let place = if indoors { "indoors" } else { "outdoors" };
            let frames = storm(&library, wind.clone(), indoors);
            std::fs::write(format!("{folder}/storm-{strength}-{place}.wav"), wav(&frames))?;
        }
    }
    Ok(())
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
        sim.player.pos = (floor + IVec3::Y).as_vec3() + Vec3::new(0.5, 0.01, 0.5);
    } else {
        sim.player.pos = sim.world.prepare(door.x - 7, door.z + 3);
    }
    let mut mixer = Mixer::new(RATE, library.fire.clone(), library.water.clone(), library.gap.clone());
    let mut random = Random::new(1);
    let mut frames = Vec::new();
    // Everything gets going first.
    for tick in -(5.0 / TICK) as i32..(STORM / TICK) as i32 {
        calmly(&mut sim);
        mixer.tell(Message::Scene(scene(&sim, 1.0)));
        noises(&sim, library, &mut random).into_iter().for_each(|play| mixer.tell(Message::Play(play)));
        let heard = (0..(RATE * TICK) as usize).map(|_| mixer.frame());
        if tick < 0 { heard.for_each(drop) } else { frames.extend(heard) }
    }
    frames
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
    fn it_works_without_a_device() {
        let sim = taiga_sim::made::sim(1, 2);
        let mut audio = Audio {
            library: Library::new(),
            random: Random::new(1),
            waters: [None; WATERS],
            until_water: 0,
            output: None,
        };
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
