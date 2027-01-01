//! Puts together what's heard: sounds from where they are, running water, the wind and the rain.

use crate::echo::{Echo, HIGH};
use crate::sounds::{Filter, Library, RATE, Random};
use glam::{IVec3, Vec3};
use std::sync::Arc;
use taiga_sim::Point;
use taiga_sim::hearing::{Outside, Way, fades};
use taiga_sim::places::same;

/// The most sounds at once. Any more aren't heard.
const VOICES: usize = 48;
/// More of them, for what goes on and on. Some are still fading out.
const STEADY: usize = 2 * (FIRES + WATERS + GAPS);
/// The most fires at once.
pub const FIRES: usize = 4;
/// How loud a fire is, and how far it can be heard.
const FIRE: (f32, f32) = (0.35, FIRE_REACH);
pub const FIRE_REACH: f32 = 16.0;
/// The same for running water.
pub const WATERS: usize = 6;
const WATER: (f32, f32) = (0.25, WATER_REACH);
pub const WATER_REACH: f32 = 24.0;
/// And for wind in gaps in walls.
pub const GAPS: usize = 4;
const GAP: (f32, f32) = (0.24, GAP_REACH);
pub const GAP_REACH: f32 = 14.0;
/// How far from the open air a storm is still heard.
pub const STORM_REACH: f32 = 48.0;
/// Frames between changes to how things are heard.
const BLOCK: usize = 64;

/// A sound that plays once.
pub struct Play {
    /// Which one it is, for `Message::Way`.
    pub id: u32,
    pub samples: Arc<[f32]>,
    pub way: Way,
    pub gain: f32,
    pub reach: f32,
    /// How fast it plays: more is higher.
    pub pitch: f32,
}

/// What sounds all the time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Source {
    pub at: IVec3,
    pub way: Way,
    /// Next to how loud it usually is. A fire that bellows blow on is louder than 1.
    pub loud: f32,
    /// How fast it plays.
    pub pitch: f32,
}

/// What there is to hear all the time, and where from.
#[derive(Clone, Copy)]
pub struct Scene {
    pub ears: Vec3,
    pub yaw: f32,
    /// 1 in a mild storm, and up to 2, on average.
    pub wind: f32,
    /// How hard it's blowing right now, 0 to 1, on the left and on the right.
    pub gust: [f32; 2],
    /// 0 to 1.
    pub rain: f32,
    /// How much of the wind and the rain gets here: the low part of it, and the high one.
    pub outside: [Outside; 2],
    /// How far sounds go on between walls, low and high ones: see `Hearing::echo`.
    pub echo: [f32; 2],
    pub fires: [Option<Source>; FIRES],
    pub waters: [Option<Source>; WATERS],
    /// Gaps in walls that the wind blows through.
    pub gaps: [Option<Source>; GAPS],
    /// How loud all of it is, 0 to 1.
    pub volume: f32,
}

impl Default for Scene {
    /// Out in the open, with nothing to hear.
    fn default() -> Self {
        Self {
            ears: Vec3::ZERO,
            yaw: 0.0,
            wind: 0.0,
            gust: [0.0; 2],
            rain: 0.0,
            outside: [Outside::OPEN; 2],
            echo: [0.0; 2],
            fires: [None; FIRES],
            waters: [None; WATERS],
            gaps: [None; GAPS],
            volume: 0.0,
        }
    }
}

// Scenes are big, but nothing is to be freed on the thread that plays sound.
#[allow(clippy::large_enum_variant)]
pub enum Message {
    Play(Play),
    /// How one that may still play is heard from now on.
    Way(u32, Way),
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
    fn steady(&self) -> impl Iterator<Item = (Steady, Source)> {
        let fires = self.fires.into_iter().flatten().map(|s| (Steady::Fire, s));
        let waters = self.waters.into_iter().flatten().map(|s| (Steady::Water, s));
        let gaps = self.gaps.into_iter().flatten().map(|s| (Steady::Gap, s));
        fires.chain(waters).chain(gaps)
    }

    /// The way that's to the right.
    fn right(&self) -> Vec3 {
        let (sin, cos) = self.yaw.sin_cos();
        Vec3::new(cos, 0.0, sin)
    }
}

/// How loud each ear hears something: the low part of it, and the high one.
fn hear(scene: &Scene, way: &Way, (gain, reach): (f32, f32)) -> [[f32; 2]; 2] {
    // Those who hear it may have crossed the seam of the world since it began.
    let to = Point::from(way.from) - Point::from(scene.ears);
    let distance = to.length();
    let right = to.dot(scene.right()) / distance.max(1.0);
    let ears = [-right, right].map(|facing| gain * fades(distance, reach) * ((1.0 + 0.9 * facing) / 2.0).sqrt());
    way.left.map(|left| ears.map(|ear| ear * left))
}

/// How loud each ear hears a storm, next to out in the open: the low part of it, and the high one.
fn hear_outside(scene: &Scene) -> [[f32; 2]; 2] {
    scene.outside.map(|Outside { all, from }| {
        let right = from.dot(scene.right());
        [-right, right].map(|facing| (all + 0.9 * facing).max(0.0).sqrt())
    })
}

/// A sound that's playing.
struct Voice {
    samples: Arc<[f32]>,
    id: Option<u32>,
    way: Way,
    loudness: (f32, f32),
    pitch: f32,
    /// How far along it is, in samples.
    position: f32,
    /// How much faster than that it plays now.
    faster: f32,
    /// The fire, water or gap that it's of.
    steady: Option<(Steady, IVec3)>,
    /// How loud its low part is for each ear, and its high one. Not known before it starts.
    gains: Option<[[f32; 2]; 2]>,
    split: Filter,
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
        let source = self.steady.and_then(|s| scene.steady().find(|o| is_same((o.0, o.1.at), s))).map(|o| o.1);
        let goes_on = self.steady.is_none() || source.is_some();
        self.way = source.map_or(self.way, |s| s.way);
        let loud = source.map_or(f32::from(u8::from(goes_on)), |s| s.loud);
        let target = hear(scene, &self.way, self.loudness).map(|ears| ears.map(|gain| gain * loud));
        // These start softly.
        let mut gains = self.gains.unwrap_or(if self.steady.is_some() { [[0.0; 2]; 2] } else { target });
        // Water that's farther than the rest comes and goes as the player walks.
        let quick = if matches!(self.steady, Some((Steady::Water | Steady::Gap, _))) { 4.0 } else { 60.0 };
        let blend = 1.0 - (-quick / rate).exp();
        let faster = source.map_or(self.faster, |s| s.pitch);
        for frame in out {
            let x = self.sample();
            let low = self.split.split(x)[0];
            for ((x, gains), target) in [low, x - low].into_iter().zip(&mut gains).zip(target) {
                for ((out, gain), target) in frame.iter_mut().zip(gains).zip(target) {
                    *gain += (target - *gain) * blend;
                    *out += x * *gain;
                }
            }
            self.faster += (faster - self.faster) * blend;
            self.position += self.pitch * self.faster * RATE / rate;
            if self.steady.is_some() {
                self.position %= self.samples.len() as f32;
            }
        }
        self.gains = Some(gains);
        match self.steady {
            Some(_) => goes_on || gains.iter().flatten().any(|&gain| gain > 1e-4),
            None => self.position < self.samples.len() as f32,
        }
    }
}

struct Wind {
    random: Random,
    strength: f32,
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
        let gains = gusts.map(|gust| {
            let swell = 0.35 + 0.65 * gust;
            // The strongest storms never let up.
            let howls = gust.max(0.6 * (strength - 1.0));
            let body = (0.22 + 1.0 * strength) * swell;
            (body, 1.6 * storm * howls * howls, 0.14 * storm * swell)
        });
        for frame in out {
            for side in 0..2 {
                let (body, whistle, hiss) = gains[side];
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
    /// It follows what the scene says, so that nothing changes at once.
    strength: f32,
    /// For each ear.
    filters: [Filter; 2],
}

impl Rain {
    fn new() -> Self {
        Self { random: Random::new(0x4A17), strength: 0.0, filters: Default::default() }
    }

    fn mix(&mut self, scene: &Scene, rate: f32, out: &mut [[f32; 2]]) {
        let towards = 1.0 - (-(out.len() as f32) / rate / 0.5).exp();
        self.strength += (scene.rain - self.strength) * towards;
        if self.strength < 0.001 {
            return;
        }
        for filter in &mut self.filters {
            filter.tune(rate, 2600.0, 0.6);
        }
        let gain = 0.16 * self.strength;
        for frame in out {
            for (x, filter) in frame.iter_mut().zip(&mut self.filters) {
                let [low, band, high] = filter.split(self.random.next());
                *x += (low * 0.6 + band * 0.5 + high * 0.35) * gain;
            }
        }
    }
}

/// The wind and the rain, as much of them as gets to where the ears are.
struct Storm {
    wind: Wind,
    rain: Rain,
    /// How loud each ear hears their low part, and their high one.
    gains: [[f32; 2]; 2],
    split: [Filter; 2],
}

impl Storm {
    fn mix(&mut self, scene: &Scene, rate: f32, out: &mut [[f32; 2]; BLOCK]) {
        let mut all = [[0.0; 2]; BLOCK];
        self.wind.mix(scene, rate, &mut all);
        self.rain.mix(scene, rate, &mut all);
        let target = hear_outside(scene);
        let blend = 1.0 - (-6.0 / rate).exp();
        for (out, storm) in out.iter_mut().zip(all) {
            for side in 0..2 {
                let low = self.split[side].split(storm[side])[0];
                for (part, x) in [low, storm[side] - low].into_iter().enumerate() {
                    let gain = &mut self.gains[part][side];
                    *gain += (target[part][side] - *gain) * blend;
                    out[side] += x * *gain;
                }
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
    storm: Storm,
    echo: Echo,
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
            storm: Storm {
                wind: Wind::new(),
                rain: Rain::new(),
                gains: [[1.0; 2]; 2],
                split: [Filter::new(rate, HIGH, 0.7); 2],
            },
            echo: Echo::new(rate),
            volume: 0.0,
            block: [[0.0; 2]; BLOCK],
            given: BLOCK,
        }
    }

    pub fn tell(&mut self, message: Message) {
        match message {
            Message::Play(Play { id, samples, way, gain, reach, pitch }) => {
                self.start(Voice {
                    samples,
                    id: Some(id),
                    way,
                    loudness: (gain, reach),
                    pitch,
                    position: 0.0,
                    faster: 1.0,
                    steady: None,
                    gains: None,
                    split: Filter::new(self.rate, HIGH, 0.7),
                });
            }
            Message::Way(id, way) => {
                self.voices.iter_mut().filter(|v| v.id == Some(id)).for_each(|v| v.way = way);
            }
            Message::Scene(scene) => {
                self.scene = scene;
                for (kind, source) in scene.steady() {
                    let p = source.at;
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
                        id: None,
                        way: source.way,
                        loudness,
                        pitch: 1.0,
                        position: samples.len() as f32 * start,
                        samples,
                        faster: source.pitch,
                        steady: Some((kind, p)),
                        gains: None,
                        split: Filter::new(self.rate, HIGH, 0.7),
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
            let Self { scene, rate, block, voices, storm, echo, .. } = self;
            voices.retain_mut(|voice| voice.mix(scene, *rate, block));
            storm.mix(scene, *rate, block);
            echo.mix(scene.echo, block);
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

    fn quiet() -> Scene {
        Scene { gust: [0.5; 2], volume: 1.0, ..Scene::default() }
    }

    /// Something that's right there, with nothing in its way.
    fn source(at: IVec3) -> Option<Source> {
        Some(Source { at, way: Way::straight(at.as_vec3() + 0.5), loud: 1.0, pitch: 1.0 })
    }

    /// How loud each ear hears a scene, once it has settled.
    fn loudness(scene: Scene) -> [f32; 2] {
        // Fewer frames than any device plays, as they take long to mix, but enough for what's loud.
        const RATE: usize = 12000;
        // What isn't there isn't made, as that takes long too.
        let made = |sources: &[Option<Source>], make: fn() -> Vec<f32>| {
            if sources.iter().any(Option::is_some) { make().into() } else { [0.0].into() }
        };
        let mut mixer = Mixer::new(
            RATE as f32,
            made(&scene.fires, crate::sounds::fire),
            made(&scene.waters, crate::sounds::water),
            made(&scene.gaps, crate::sounds::gap),
        );
        mixer.tell(Message::Scene(scene));
        (0..RATE * 4).for_each(|_| _ = mixer.frame());
        let mut sums = [0.0; 2];
        for _ in 0..RATE * 8 {
            let frame = mixer.frame();
            (0..2).for_each(|i| sums[i] += frame[i] * frame[i]);
        }
        sums.map(|sum: f32| (sum / (RATE as f32 * 8.0)).sqrt())
    }

    #[test]
    fn it_comes_from_where_it_is() {
        let gains = |yaw, at| hear(&Scene { yaw, ..quiet() }, &Way::straight(at), (1.0, 50.0))[0];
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
        let wind = |wind| loudness(Scene { wind, ..quiet() })[0];
        let (calm, storm, worst) = (wind(0.0), wind(1.0), wind(2.0));
        assert!(calm > 0.001);
        assert!(storm > 5.0 * calm, "{storm} {calm}");
        assert!(worst > 1.3 * storm, "{worst} {storm}");
    }

    #[test]
    fn it_can_be_turned_down() {
        let wind = |volume| loudness(Scene { volume, ..quiet() })[0];
        let (loud, quiet) = (wind(1.0), wind(0.25));
        assert!((0.2..0.3).contains(&(quiet / loud)), "{loud} {quiet}");
    }

    /// It's heard as loud as it gets in, duller through walls, and from the side that it comes in from.
    #[test]
    fn storms_are_heard_as_they_get_in() {
        let storm = Scene { rain: 1.0, wind: 1.0, ..quiet() };
        let within = |low, high, from| {
            let outside = [low, high].map(|all| Outside { all, from: from * all });
            loudness(Scene { outside, ..storm })
        };
        let ([open, _], [walls, _]) = (loudness(storm), within(0.16, 0.02, Vec3::ZERO));
        assert!((0.05..0.45).contains(&(walls / open)), "{open} {walls}");
        let [left, right] = within(0.16, 0.16, Vec3::X);
        assert!(right > 2.0 * left, "{left} {right}");
        assert!(within(0.0, 0.0, Vec3::ZERO)[0] < 1e-6);
    }

    #[test]
    fn a_sound_is_heard_as_its_way_changes() {
        let mut mixer = Mixer::new(48000.0, vec![0.0; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        mixer.tell(Message::Scene(Scene { outside: [Outside { all: 0.0, from: Vec3::ZERO }; 2], ..quiet() }));
        let (samples, way) = (vec![0.5; 480_000].into(), Way::straight(Vec3::X));
        mixer.tell(Message::Play(Play { id: 7, samples, way, gain: 1.0, reach: 9.0, pitch: 1.0 }));
        let mut later = || (0..24000).map(|_| mixer.frame()).last().unwrap()[1];
        let before = later();
        mixer.tell(Message::Way(7, Way { left: [0.2; 2], ..way }));
        let mut later = || (0..24000).map(|_| mixer.frame()).last().unwrap()[1];
        let after = later();
        assert!((0.15..0.3).contains(&(after / before)), "{before} {after}");
    }

    #[test]
    fn fires_are_heard_until_they_go_out() {
        let mut fires = [None; FIRES];
        fires[0] = source(IVec3::new(3, 0, 0));
        let [left, right] = loudness(Scene { fires, ..quiet() });
        let [calm, _] = loudness(quiet());
        assert!(right > left && left > calm, "{left} {right} {calm}");
        let mut mixer = Mixer::new(48000.0, vec![0.5; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        for fires in [fires, [None; FIRES]] {
            mixer.tell(Message::Scene(Scene { fires, ..quiet() }));
            (0..48000).for_each(|_| _ = mixer.frame());
        }
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn fires_burn_on_as_the_ears_cross_the_seam() {
        let mut mixer = Mixer::new(48000.0, vec![0.5; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        for x in [3, 3 - AROUND] {
            let mut fires = [None; FIRES];
            fires[0] = source(IVec3::new(x, 0, 0));
            mixer.tell(Message::Scene(Scene { fires, ..quiet() }));
            (0..4800).for_each(|_| _ = mixer.frame());
            assert_eq!(mixer.voices.len(), 1);
        }
    }

    #[test]
    fn water_is_heard_from_where_it_is() {
        let mut waters = [None; WATERS];
        waters[0] = source(IVec3::new(4, 0, 0));
        let [left, right] = loudness(Scene { waters, ..quiet() });
        let [calm, _] = loudness(quiet());
        assert!(right > left && right > 1.2 * calm, "{left} {right} {calm}");
    }

    #[test]
    fn gaps_whistle() {
        let mut gaps = [None; GAPS];
        gaps[0] = source(IVec3::new(3, 0, 0));
        let [left, right] = loudness(Scene { gaps, ..quiet() });
        let [calm, _] = loudness(quiet());
        assert!(right > left && right > 1.2 * calm, "{left} {right} {calm}");
    }

    /// Gusts are heard from the side that they come from.
    #[test]
    fn gusts_are_heard() {
        let [left, right] = loudness(Scene { wind: 1.0, gust: [1.0, 0.0], ..quiet() });
        assert!(left > 1.5 * right, "{left} {right}");
    }

    #[test]
    fn sounds_end_and_menus_are_silent() {
        let mut mixer = Mixer::new(44100.0, vec![0.0; 10].into(), vec![0.0; 10].into(), vec![0.0; 10].into());
        mixer.tell(Message::Scene(quiet()));
        for _ in 0..1000 {
            let samples = vec![0.5; 1000].into();
            mixer.tell(Message::Play(Play {
                id: 0,
                samples,
                way: Way::straight(Vec3::X),
                gain: 1.0,
                reach: 9.0,
                pitch: 1.0,
            }));
        }
        assert_eq!(mixer.voices.len(), VOICES);
        for _ in 0..44100 {
            assert!(mixer.frame().iter().all(|x| x.abs() <= 1.0));
        }
        assert!(mixer.voices.is_empty());
        mixer.tell(Message::Scene(Scene { volume: 0.0, wind: 1.0, ..quiet() }));
        (0..44100).for_each(|_| _ = mixer.frame());
        assert!(mixer.frame()[0].abs() < 1e-4);
    }
}
