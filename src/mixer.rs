//! Puts together what's heard: sounds from where they are, running water, the wind and the rain.

use crate::sounds::{Filter, Library, RATE, Random};
use glam::{IVec3, Vec3};
use std::sync::Arc;
use taiga_sim::Point;
use taiga_sim::places::same;

/// The most sounds at once. Any more aren't heard.
const VOICES: usize = 48;
/// More of them, for what goes on and on. Some are still fading out.
const STEADY: usize = 2 * (FIRES + WATERS + GAPS);
/// The most fires at once.
pub const FIRES: usize = 4;
/// How loud a fire is, and how far it can be heard.
const FIRE: (f32, f32) = (0.35, 16.0);
/// The same for running water.
pub const WATERS: usize = 6;
const WATER: (f32, f32) = (0.25, 24.0);
/// And for wind in gaps in walls.
pub const GAPS: usize = 4;
const GAP: (f32, f32) = (0.24, 14.0);
/// Frames between changes to how things are heard.
const BLOCK: usize = 64;

/// A sound that plays once.
pub struct Play {
    pub samples: Arc<[f32]>,
    pub at: Vec3,
    pub gain: f32,
    pub reach: f32,
    /// How fast it plays: more is higher.
    pub pitch: f32,
}

/// What there is to hear all the time, and where from.
#[derive(Clone, Copy, Default)]
pub struct Scene {
    pub ears: Vec3,
    pub yaw: f32,
    /// 1 in a mild storm, and up to 2, on average.
    pub wind: f32,
    /// How hard it's blowing right now, 0 to 1, on the left and on the right.
    pub gust: [f32; 2],
    /// How much of the wind and rain is heard as far in as this, 0 to 1. None is deep in a cave.
    pub outside: f32,
    /// Whether walls keep the wind out.
    pub indoors: bool,
    /// 0 to 1, and whether it's heard from under a roof.
    pub rain: f32,
    pub under_roof: bool,
    /// Where they are, and how loud: up to 1, or more if bellows blow on them.
    pub fires: [Option<(IVec3, f32)>; FIRES],
    pub waters: [Option<(IVec3, f32)>; WATERS],
    /// Gaps in walls that the wind blows through: where they are, how loud, and how fast it plays.
    pub gaps: [Option<(IVec3, f32, f32)>; GAPS],
    /// How loud all of it is, 0 to 1.
    pub volume: f32,
}

// Scenes are big, but nothing is to be freed on the thread that plays sound.
#[allow(clippy::large_enum_variant)]
pub enum Message {
    Play(Play),
    Scene(Scene),
}

/// What goes on and on.
#[derive(Clone, Copy, PartialEq)]
enum Steady {
    Fire,
    Water,
    Gap,
}

/// Whether it's one sound, also once the ears have crossed the seam of the world, and it's said to be across that.
fn is_same(a: (Steady, IVec3), b: (Steady, IVec3)) -> bool {
    a.0 == b.0 && same(a.1, b.1)
}

impl Scene {
    fn steady(&self) -> impl Iterator<Item = (Steady, IVec3, f32, f32)> {
        // A fire that's blown on roars and crackles faster.
        let fires = self.fires.into_iter().flatten().map(|(p, loud)| (Steady::Fire, p, loud, loud.max(1.0).powf(0.3)));
        let waters = self.waters.into_iter().flatten().map(|(p, loud)| (Steady::Water, p, loud, 1.0));
        let gaps = self.gaps.into_iter().flatten().map(|(p, loud, pitch)| (Steady::Gap, p, loud, pitch));
        fires.chain(waters).chain(gaps)
    }
}

/// How loud each ear hears something at a point.
fn hear(scene: &Scene, at: Vec3, (gain, reach): (f32, f32)) -> [f32; 2] {
    // Those who hear it may have crossed the seam of the world since it began.
    let to = Point::from(at) - Point::from(scene.ears);
    let distance = to.length();
    let near = (1.0 - distance / reach).max(0.0);
    let (sin, cos) = scene.yaw.sin_cos();
    let right = to.dot(Vec3::new(cos, 0.0, sin)) / distance.max(1.0);
    [-right, right].map(|facing| gain * near * near * ((1.0 + 0.9 * facing) / 2.0).sqrt())
}

/// A sound that's playing.
struct Voice {
    samples: Arc<[f32]>,
    at: Vec3,
    loudness: (f32, f32),
    pitch: f32,
    /// How far along it is, in samples.
    position: f32,
    /// How much faster than that it plays now.
    faster: f32,
    /// The fire, water or gap that it's of.
    steady: Option<(Steady, IVec3)>,
    /// For each ear. Not known before it starts.
    gains: Option<[f32; 2]>,
}

impl Voice {
    fn sample(&self) -> f32 {
        let (i, t) = (self.position as usize, self.position.fract());
        let get = |i: usize| match self.steady {
            Some(_) => self.samples[i % self.samples.len()],
            None => self.samples.get(i).copied().unwrap_or(0.0),
        };
        get(i) * (1.0 - t) + get(i + 1) * t
    }

    /// Add it to a block of frames. Returns whether it goes on.
    fn mix(&mut self, scene: &Scene, rate: f32, out: &mut [[f32; 2]]) -> bool {
        let loud = self.steady.map(|s| scene.steady().find(|o| is_same((o.0, o.1), s)).map(|o| (o.2, o.3)));
        let goes_on = loud != Some(None);
        let target =
            hear(scene, self.at, self.loudness).map(|gain| gain * loud.map_or(1.0, |l| l.map_or(0.0, |l| l.0)));
        // These start softly.
        let mut gains = self.gains.unwrap_or(if self.steady.is_some() { [0.0; 2] } else { target });
        // Water that's farther than the rest comes and goes as the player walks.
        let quick = if matches!(self.steady, Some((Steady::Water | Steady::Gap, _))) { 4.0 } else { 60.0 };
        let blend = 1.0 - (-quick / rate).exp();
        let faster = loud.flatten().map_or(self.faster, |l| l.1);
        for frame in out {
            let x = self.sample();
            for ((out, gain), target) in frame.iter_mut().zip(&mut gains).zip(target) {
                *gain += (target - *gain) * blend;
                *out += x * *gain;
            }
            self.faster += (faster - self.faster) * blend;
            self.position += self.pitch * self.faster * RATE / rate;
            if self.steady.is_some() {
                self.position %= self.samples.len() as f32;
            }
        }
        self.gains = Some(gains);
        match self.steady {
            Some(_) => goes_on || gains.iter().any(|&gain| gain > 1e-4),
            None => self.position < self.samples.len() as f32,
        }
    }
}

struct Wind {
    random: Random,
    strength: f32,
    /// How much of it walls keep out, 0 to 1.
    muffled: f32,
    /// How much of it is heard this far in, as in `Scene`.
    outside: f32,
    /// How hard it's gusting, 0 to 1, for each ear.
    gust: [f32; 2],
    /// Seconds.
    time: f32,
    /// For each ear.
    body: [Filter; 2],
    whistle: [Filter; 2],
    hiss: [Filter; 2],
}

impl Wind {
    fn new() -> Self {
        Self {
            random: Random::new(0x817D),
            strength: 0.0,
            muffled: 0.0,
            outside: 0.0,
            gust: [0.5; 2],
            time: 0.0,
            body: Default::default(),
            whistle: Default::default(),
            hiss: Default::default(),
        }
    }

    fn mix(&mut self, scene: &Scene, rate: f32, out: &mut [[f32; 2]]) {
        let passed = out.len() as f32 / rate;
        self.time = (self.time + passed) % 1000.0;
        let towards = |seconds: f32| 1.0 - (-passed / seconds).exp();
        for (gust, to) in self.gust.iter_mut().zip(scene.gust) {
            *gust += (to - *gust) * towards(0.3);
        }
        self.strength += (scene.wind - self.strength) * towards(1.0);
        self.muffled += (f32::from(u8::from(scene.indoors)) - self.muffled) * towards(0.5);
        self.outside += (scene.outside - self.outside) * towards(0.5);
        let strength = self.strength;
        let storm = ((strength - 0.4) / 0.6).clamp(0.0, 2.0);
        // It whistles around things, up and down.
        let sway = (self.time * 0.9).sin() * 40.0;
        let gusts = self.gust;
        for side in 0..2 {
            let gust = gusts[side];
            let apart = 1.0 + 0.04 * side as f32;
            self.body[side].tune(rate, (180.0 + 320.0 * gust * (0.4 + strength)) * apart, 0.7);
            self.whistle[side].tune(rate, (430.0 + 420.0 * gust + sway) * apart, 14.0);
            self.hiss[side].tune(rate, 3800.0, 0.7);
        }
        // Walls let the low part of it through the most.
        let through = |most: f32| 1.0 - (1.0 - most) * self.muffled;
        let gains = gusts.map(|gust| {
            let swell = 0.35 + 0.65 * gust;
            let outside = self.outside;
            // The strongest storms never let up.
            let howls = gust.max(0.6 * (strength - 1.0));
            let body = (0.22 + 1.0 * strength) * swell * through(0.4);
            let whistle = 1.6 * storm * howls * howls * through(0.25);
            [body, whistle, 0.14 * storm * swell * through(0.0)].map(|gain| gain * outside)
        });
        for frame in out {
            for side in 0..2 {
                let [body, whistle, hiss] = gains[side];
                let x = self.random.next();
                let [low, band, _] = self.body[side].split(x);
                let high = self.hiss[side].split(x)[2];
                frame[side] += (low * 0.9 + band * 0.5) * body + self.whistle[side].split(x)[1] * whistle + high * hiss;
            }
        }
    }
}

struct Rain {
    random: Random,
    /// They follow what the scene says, so that nothing changes at once.
    strength: f32,
    muffled: f32,
    /// For each ear.
    filters: [Filter; 2],
}

impl Rain {
    fn new() -> Self {
        Self { random: Random::new(0x4A17), strength: 0.0, muffled: 0.0, filters: Default::default() }
    }

    fn mix(&mut self, scene: &Scene, rate: f32, out: &mut [[f32; 2]]) {
        let towards = 1.0 - (-(out.len() as f32) / rate / 0.5).exp();
        self.strength += (scene.rain * scene.outside - self.strength) * towards;
        self.muffled += (f32::from(u8::from(scene.under_roof)) - self.muffled) * towards;
        if self.strength < 0.001 {
            return;
        }
        // A roof only lets the low part of it through.
        for filter in &mut self.filters {
            filter.tune(rate, 2600.0 - 1900.0 * self.muffled, 0.6);
        }
        let gain = 0.16 * self.strength;
        for frame in out {
            for (x, filter) in frame.iter_mut().zip(&mut self.filters) {
                let [low, band, high] = filter.split(self.random.next());
                *x += (low * 0.6 + band * 0.5 + high * 0.35 * (1.0 - self.muffled)) * gain;
            }
        }
    }
}

pub struct Mixer {
    /// Frames per second.
    rate: f32,
    scene: Scene,
    fire: Arc<[f32]>,
    water: Arc<[f32]>,
    gap: Arc<[f32]>,
    voices: Vec<Voice>,
    wind: Wind,
    rain: Rain,
    /// How loud all of it is.
    volume: f32,
    block: [[f32; 2]; BLOCK],
    /// How much of the block has been given out.
    given: usize,
}

impl Mixer {
    /// Plays the sounds of a library, so many frames per second.
    pub fn of(rate: f32, library: &Library) -> Self {
        Self::new(rate, library.fire.clone(), library.water.clone(), library.gap.clone())
    }

    fn new(rate: f32, fire: Arc<[f32]>, water: Arc<[f32]>, gap: Arc<[f32]>) -> Self {
        let scene = Scene::default();
        let voices = Vec::with_capacity(VOICES + STEADY);
        Self {
            rate,
            scene,
            fire,
            water,
            gap,
            voices,
            wind: Wind::new(),
            rain: Rain::new(),
            volume: 0.0,
            block: [[0.0; 2]; BLOCK],
            given: BLOCK,
        }
    }

    pub fn tell(&mut self, message: Message) {
        match message {
            Message::Play(Play { samples, at, gain, reach, pitch }) => {
                self.start(Voice {
                    samples,
                    at,
                    loudness: (gain, reach),
                    pitch,
                    position: 0.0,
                    faster: 1.0,
                    steady: None,
                    gains: None,
                });
            }
            Message::Scene(scene) => {
                self.scene = scene;
                for (kind, p, _, faster) in scene.steady() {
                    if self.voices.iter().any(|v| v.steady.is_some_and(|s| is_same(s, (kind, p)))) {
                        continue;
                    }
                    let (samples, loudness) = match kind {
                        Steady::Fire => (self.fire.clone(), FIRE),
                        Steady::Water => (self.water.clone(), WATER),
                        Steady::Gap => (self.gap.clone(), GAP),
                    };
                    // Each is somewhere else in the same recording.
                    let start = (p.x * 31 + p.z * 17).rem_euclid(97) as f32 / 97.0;
                    self.start(Voice {
                        at: p.as_vec3() + 0.5,
                        loudness,
                        pitch: 1.0,
                        position: samples.len() as f32 * start,
                        samples,
                        faster,
                        steady: Some((kind, p)),
                        gains: None,
                    });
                }
            }
        }
    }

    fn start(&mut self, voice: Voice) {
        let most = if voice.steady.is_some() { VOICES + STEADY } else { VOICES };
        if self.voices.len() < most {
            self.voices.push(voice);
        }
    }

    /// The next frame: what the left ear hears, and the right one.
    pub fn frame(&mut self) -> [f32; 2] {
        if self.given == BLOCK {
            self.given = 0;
            self.block = [[0.0; 2]; BLOCK];
            let Self { scene, rate, block, voices, wind, rain, .. } = self;
            voices.retain_mut(|voice| voice.mix(scene, *rate, block));
            wind.mix(scene, *rate, block);
            rain.mix(scene, *rate, block);
        }
        let volume = self.scene.volume;
        self.volume += (volume - self.volume) * (12.0 / self.rate);
        self.given += 1;
        // Softly, where it's too loud.
        self.block[self.given - 1].map(|x| (x * self.volume).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::torus::AROUND;

    const SCENE: Scene = Scene {
        ears: Vec3::ZERO,
        yaw: 0.0,
        wind: 0.0,
        gust: [0.5; 2],
        outside: 1.0,
        indoors: false,
        rain: 0.0,
        under_roof: false,
        fires: [None; FIRES],
        waters: [None; WATERS],
        gaps: [None; GAPS],
        volume: 1.0,
    };

    /// How loud each ear hears a scene, once it has settled.
    fn loudness(scene: Scene) -> [f32; 2] {
        let mut mixer = Mixer::new(
            48000.0,
            crate::sounds::fire().into(),
            crate::sounds::water().into(),
            crate::sounds::gap().into(),
        );
        mixer.tell(Message::Scene(scene));
        (0..48000 * 4).for_each(|_| _ = mixer.frame());
        let mut sums = [0.0; 2];
        for _ in 0..48000 * 8 {
            let frame = mixer.frame();
            (0..2).for_each(|i| sums[i] += frame[i] * frame[i]);
        }
        sums.map(|sum: f32| (sum / (48000.0 * 8.0)).sqrt())
    }

    #[test]
    fn it_comes_from_where_it_is() {
        let gains = |yaw, at| hear(&Scene { yaw, ..SCENE }, at, (1.0, 50.0));
        // Looking along -z, +x is on the right.
        let [left, right] = gains(0.0, Vec3::X * 10.0);
        assert!(right > 2.0 * left);
        // Turned right, it's straight ahead.
        let [left, right] = gains(std::f32::consts::FRAC_PI_2, Vec3::X * 10.0);
        assert!((left - right).abs() < 0.01);
        assert!(gains(0.0, Vec3::X * 20.0)[1] < right);
        assert_eq!(gains(0.0, Vec3::X * 60.0), [0.0; 2]);
        // Also from right across the seam of the world.
        assert_eq!(gains(0.0, Vec3::X * (10.0 - AROUND as f32)), gains(0.0, Vec3::X * 10.0));
    }

    #[test]
    fn storms_are_loud() {
        let wind = |wind| loudness(Scene { wind, ..SCENE })[0];
        let (calm, storm, worst) = (wind(0.0), wind(1.0), wind(2.0));
        assert!(calm > 0.001);
        assert!(storm > 5.0 * calm, "{storm} {calm}");
        assert!(worst > 1.3 * storm, "{worst} {storm}");
    }

    #[test]
    fn it_can_be_turned_down() {
        let wind = |volume| loudness(Scene { volume, ..SCENE })[0];
        let (loud, quiet) = (wind(1.0), wind(0.25));
        assert!((0.2..0.3).contains(&(quiet / loud)), "{loud} {quiet}");
    }

    #[test]
    fn roofs_muffle_rain() {
        let [dry, _] = loudness(SCENE);
        let [out, _] = loudness(Scene { rain: 1.0, ..SCENE });
        let [under, _] = loudness(Scene { rain: 1.0, under_roof: true, ..SCENE });
        assert!(out > 1.5 * under && under > 1.2 * dry, "{out} {under} {dry}");
    }

    #[test]
    fn walls_muffle_storms() {
        let [out, _] = loudness(Scene { wind: 1.0, ..SCENE });
        let [inside, _] = loudness(Scene { wind: 1.0, indoors: true, ..SCENE });
        assert!((0.2..0.6).contains(&(inside / out)), "{out} {inside}");
    }

    #[test]
    fn storms_are_not_heard_deep_in_caves() {
        let storm = Scene { wind: 2.0, rain: 1.0, ..SCENE };
        let [near, half, deep] = [1.0, 0.5, 0.0].map(|outside| loudness(Scene { outside, ..storm })[0]);
        assert!(half < near && deep < 1e-4, "{near} {half} {deep}");
    }

    #[test]
    fn fires_are_heard_until_they_go_out() {
        let mut fires = [None; FIRES];
        fires[0] = Some((IVec3::new(3, 0, 0), 1.0));
        let [left, right] = loudness(Scene { fires, ..SCENE });
        let [calm, _] = loudness(SCENE);
        assert!(right > left && left > calm, "{left} {right} {calm}");
        let mut mixer = Mixer::new(
            48000.0,
            crate::sounds::fire().into(),
            crate::sounds::water().into(),
            crate::sounds::gap().into(),
        );
        for fires in [fires, [None; FIRES]] {
            mixer.tell(Message::Scene(Scene { fires, ..SCENE }));
            (0..48000).for_each(|_| _ = mixer.frame());
        }
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn fires_burn_on_as_the_ears_cross_the_seam() {
        let mut mixer = Mixer::new(48000.0, vec![0.5; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        for x in [3, 3 - AROUND] {
            let mut fires = [None; FIRES];
            fires[0] = Some((IVec3::new(x, 0, 0), 1.0));
            mixer.tell(Message::Scene(Scene { fires, ..SCENE }));
            (0..4800).for_each(|_| _ = mixer.frame());
            assert_eq!(mixer.voices.len(), 1);
        }
    }

    #[test]
    fn water_is_heard_from_where_it_is() {
        let mut waters = [None; WATERS];
        waters[0] = Some((IVec3::new(4, 0, 0), 1.0));
        let [left, right] = loudness(Scene { waters, ..SCENE });
        let [calm, _] = loudness(SCENE);
        assert!(right > left && right > 1.2 * calm, "{left} {right} {calm}");
    }

    #[test]
    fn gaps_whistle() {
        let mut gaps = [None; GAPS];
        gaps[0] = Some((IVec3::new(3, 0, 0), 1.0, 1.0));
        let [left, right] = loudness(Scene { gaps, ..SCENE });
        let [calm, _] = loudness(SCENE);
        assert!(right > left && right > 1.2 * calm, "{left} {right} {calm}");
    }

    /// Gusts are heard from the side that they come from.
    #[test]
    fn gusts_are_heard() {
        let [left, right] = loudness(Scene { wind: 1.0, gust: [1.0, 0.0], ..SCENE });
        assert!(left > 1.5 * right, "{left} {right}");
    }

    #[test]
    fn sounds_end_and_menus_are_silent() {
        let mut mixer = Mixer::new(44100.0, vec![0.0; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        mixer.tell(Message::Scene(SCENE));
        for _ in 0..1000 {
            let samples = vec![0.5; 1000].into();
            mixer.tell(Message::Play(Play { samples, at: Vec3::X, gain: 1.0, reach: 9.0, pitch: 1.0 }));
        }
        assert_eq!(mixer.voices.len(), VOICES);
        for _ in 0..44100 {
            assert!(mixer.frame().iter().all(|x| x.abs() <= 1.0));
        }
        assert!(mixer.voices.is_empty());
        mixer.tell(Message::Scene(Scene { volume: 0.0, wind: 1.0, ..SCENE }));
        (0..44100).for_each(|_| _ = mixer.frame());
        assert!(mixer.frame()[0].abs() < 1e-4);
    }
}
