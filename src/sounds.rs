//! The sounds, made in code. There are no sound files.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use taiga_sim::{Material, Sound};

/// Samples per second.
pub const RATE: f32 = 44100.0;
/// How many of each sound there are, so that it isn't always the same.
pub const VARIANTS: usize = 4;

/// Noise, from -1 to 1.
pub struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * (self.next() * 0.5 + 0.5)
    }
}

/// Splits a signal in what's below, around and above a frequency.
#[derive(Clone, Copy, Default)]
pub struct Filter {
    a: [f32; 3],
    damping: f32,
    state: [f32; 2],
}

impl Filter {
    pub fn new(rate: f32, frequency: f32, sharpness: f32) -> Self {
        let mut filter = Self::default();
        filter.tune(rate, frequency, sharpness);
        filter
    }

    pub fn tune(&mut self, rate: f32, frequency: f32, sharpness: f32) {
        let g = (PI * (frequency / rate).clamp(0.0001, 0.45)).tan();
        self.damping = 1.0 / sharpness;
        let a = 1.0 / (1.0 + g * (g + self.damping));
        self.a = [a, g * a, g * g * a];
    }

    /// Low, band and high.
    pub fn split(&mut self, x: f32) -> [f32; 3] {
        let v3 = x - self.state[1];
        let band = self.a[0] * self.state[0] + self.a[1] * v3;
        let low = self.state[1] + self.a[1] * self.state[0] + self.a[2] * v3;
        self.state = [2.0 * band - self.state[0], 2.0 * low - self.state[1]];
        [low, band * self.damping, x - self.damping * band - low]
    }
}

fn silence(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * RATE) as usize]
}

/// Add a sound to another, from a time on.
fn add(to: &mut [f32], at: f32, sound: &[f32], gain: f32) {
    let start = (at * RATE) as usize;
    for (a, b) in to.iter_mut().skip(start).zip(sound) {
        *a += b * gain;
    }
}

fn each(seconds: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(seconds * RATE) as usize).map(|i| sample(i as f32 / RATE)).collect()
}

/// Rises to 1 in `attack` seconds, and falls back to 0 in the last `release`.
fn envelope(t: f32, length: f32, attack: f32, release: f32) -> f32 {
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    smooth(t / attack) * smooth((length - t) / release)
}

/// Something dull and heavy.
fn thump(frequency: f32, decay: f32) -> Vec<f32> {
    let mut phase = 0.0;
    each(decay * 6.0, |t| {
        phase += frequency * (1.0 + 1.5 * (-t * 45.0).exp()) / RATE;
        (phase * TAU).sin() * (-t / decay).exp() * (t * 400.0).min(1.0)
    })
}

/// Something hard.
fn knock(random: &mut Random, frequency: f32, decay: f32) -> Vec<f32> {
    let partials = [(1.0, 1.0), (2.76, 0.5), (5.4, 0.25)].map(|(f, g)| (f * random.between(0.95, 1.05), g));
    each(decay * 6.0, |t| {
        let tone = |(f, g): (f32, f32)| (t * f * frequency * TAU).sin() * g * (-t * f.sqrt() / decay).exp();
        partials.map(tone).iter().sum::<f32>() * 0.6 + random.next() * 0.4 * (-t * 500.0).exp()
    })
}

/// Many tiny cracks.
fn crunch(random: &mut Random, length: f32, grains: usize, (low, high): (f32, f32), decay: f32) -> Vec<f32> {
    let mut out = silence(length + decay * 6.0);
    for _ in 0..grains {
        // More and louder ones early on.
        let along = random.between(0.0, 1.0).powf(1.4);
        let (at, gain) = (length * along, random.between(0.1, 1.0).powi(2) * (1.0 - along));
        let mut filter = Filter::new(RATE, random.between(low, high), 2.0);
        let grain = each(decay * 6.0, |t| filter.split(random.next())[1] * (-t / decay).exp());
        add(&mut out, at, &grain, gain);
    }
    out
}

/// Something soft brushing past.
fn swish(random: &mut Random, length: f32, frequency: f32) -> Vec<f32> {
    let mut filter = Filter::new(RATE, frequency, 0.8);
    each(length, |t| filter.split(random.next())[1] * envelope(t, length, length * 0.3, length * 0.7))
}

fn splash(random: &mut Random, length: f32, bubbles: usize) -> Vec<f32> {
    let mut out = silence(length + 0.2);
    let spray = swish(random, length, 1400.0);
    add(&mut out, 0.0, &spray, 0.6);
    for _ in 0..bubbles {
        let frequency = random.between(350.0, 1100.0);
        let bubble = each(0.1, |t| (t * frequency * (1.0 + 4.0 * t) * TAU).sin() * (-t * 45.0).exp());
        add(&mut out, length * random.between(0.0, 1.0), &bubble, random.between(0.1, 0.5));
    }
    out
}

/// A material being touched. `weight` is about 0.4 for a light step and 1.5 for something breaking.
fn touch(material: Material, weight: f32, random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.2 + 0.4 * weight);
    let length = 0.08 + 0.12 * weight;
    let many = |n: f32| (n * (0.4 + weight)) as usize;
    let mut layer = |sound: Vec<f32>, gain| add(&mut out, 0.0, &sound, gain);
    match material {
        Material::Snow => {
            layer(crunch(random, length, many(90.0), (700.0, 3800.0), 0.004), 0.5);
            layer(thump(75.0, 0.03), 0.4 * weight);
        }
        Material::Earth => {
            layer(thump(95.0, 0.03), 0.8);
            layer(swish(random, length, 600.0), 0.8);
            layer(crunch(random, length, many(14.0), (600.0, 2200.0), 0.005), 0.5);
        }
        Material::Grass => {
            layer(swish(random, length, 2600.0), 0.6);
            layer(thump(85.0, 0.025), 0.6);
        }
        Material::Stone => {
            layer(knock(random, 780.0, 0.012), 0.6);
            layer(crunch(random, length, many(18.0), (1500.0, 5200.0), 0.006), 0.7);
            layer(thump(120.0, 0.02), 0.3 * weight);
        }
        Material::Wood => {
            let frequency = random.between(170.0, 215.0);
            layer(knock(random, frequency, 0.035), 1.0);
            layer(crunch(random, length, many(8.0), (900.0, 3000.0), 0.006), 0.5 * weight);
        }
        Material::Leaves => {
            layer(crunch(random, length, many(60.0), (2500.0, 8000.0), 0.003), 0.6);
            layer(swish(random, length, 3500.0), 0.3);
        }
        Material::Water => layer(splash(random, length * 1.6, many(10.0)), 1.0),
    }
    out
}

/// Two pieces clacking together in a hand that takes them up.
fn pick_up(material: Material, random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.4);
    let (frequency, decay) = match material {
        Material::Stone => (random.between(1100.0, 1300.0), 0.012),
        _ => (random.between(420.0, 500.0), 0.02),
    };
    add(&mut out, 0.0, &swish(random, 0.16, 1500.0), 0.3);
    add(&mut out, 0.01, &knock(random, frequency, decay), 0.8);
    // The second one higher, as it's the end of it.
    add(&mut out, random.between(0.07, 0.09), &knock(random, frequency * 1.3, decay), 1.0);
    out
}

/// A voice: a tone with overtones, at a frequency and loudness for each time.
fn voice(random: &mut Random, length: f32, breath: f32, at: impl Fn(f32) -> (f32, f32)) -> Vec<f32> {
    let mut phase = 0.0;
    let mut filter = Filter::new(RATE, 900.0, 1.5);
    each(length, |t| {
        let (frequency, gain) = at(t);
        phase = (phase + frequency / RATE) % 1.0;
        let tone = |(i, g): (f32, f32)| (phase * i * TAU).sin() * g;
        let tones: f32 = [(1.0, 1.0), (2.0, 0.45), (3.0, 0.16), (4.0, 0.07)].map(tone).iter().sum();
        (tones + breath * filter.split(random.next())[1]) * gain
    })
}

/// What an animal's voice is shaped by.
struct Throat {
    /// Frequency, sharpness and gain of each resonance.
    resonances: [(f32, f32, f32); 4],
    /// It's quieter and quieter above this frequency.
    top: f32,
    /// How hoarse it is.
    breath: f32,
    /// How uneven its pitch and loudness are, 0 to 1.
    rough: f32,
    /// How many times a second it shudders, and how much, 0 to 1.
    shudder: (f32, f32),
}

/// What a voice does at some time.
struct Moment {
    pitch: f32,
    gain: f32,
    /// How far the mouth is open: 1 for the throat's own resonances, and more for higher ones.
    open: f32,
}

/// Vocal cords that clap shut again and again, heard through a throat.
fn cry(random: &mut Random, length: f32, throat: &Throat, at: impl Fn(f32) -> Moment) -> Vec<f32> {
    let mut filters = throat.resonances.map(|(f, sharpness, _)| Filter::new(RATE, f, sharpness));
    let mut dull = Filter::new(RATE, throat.top, 0.7);
    let (mut phase, mut jitter, mut loud) = (0.0, 1.0, 1.0);
    let (mut shudder, mut shudder_rate, mut shudder_depth) = (0.0, throat.shudder.0, throat.shudder.1);
    let mut weak = false;
    let mut i = 0;
    each(length, |t| {
        let Moment { pitch, gain, open } = at(t);
        if i % 64 == 0 {
            for (filter, (f, sharpness, _)) in filters.iter_mut().zip(throat.resonances) {
                filter.tune(RATE, f * open, sharpness);
            }
        }
        i += 1;
        phase += pitch * jitter / RATE;
        if phase >= 1.0 {
            phase -= 1.0;
            weak = !weak;
            jitter = 1.0 + throat.rough * 0.25 * random.next();
            // Every other one is weaker, which is what makes a voice rough rather than noisy.
            loud = 1.0 - throat.rough * (random.between(0.0, 0.5) + if weak { 0.3 } else { 0.0 });
        }
        shudder += shudder_rate / RATE;
        if shudder >= 1.0 {
            shudder -= 1.0;
            shudder_rate = throat.shudder.0 * random.between(0.75, 1.3);
            shudder_depth = throat.shudder.1 * random.between(0.5, 1.0);
        }
        // They open slowly and close quickly.
        let flow = match phase {
            p if p < 0.45 => (p / 0.45 * PI).sin(),
            p if p < 0.62 => -2.6 * ((p - 0.45) / 0.17 * PI / 2.0).sin(),
            _ => 0.0,
        };
        let opened = if phase < 0.62 { 1.0 } else { 0.35 };
        let x = (flow * loud + throat.breath * random.next() * opened)
            * (1.0 - shudder_depth * (0.5 - 0.5 * (shudder * TAU).cos()));
        let heard = filters.iter_mut().zip(throat.resonances).map(|(filter, (_, _, g))| filter.split(x)[1] * g);
        dull.split(heard.sum())[0] * gain
    })
}

/// A value that wanders between -1 and 1, about `rate` times a second.
fn wander(random: &mut Random, rate: f32) -> impl Fn(f32) -> f32 + use<> {
    let waves = [0.37, 0.61, 1.0].map(|f| (f * rate * random.between(0.85, 1.15), random.between(0.0, TAU)));
    move |t| waves.iter().map(|(f, start)| (t * f * TAU + start).sin()).sum::<f32>() / 3.0
}

fn howl(random: &mut Random) -> Vec<f32> {
    let length = random.between(4.2, 6.0);
    let pitch = random.between(350.0, 430.0);
    // It starts low, is highest early on, and sinks slowly.
    let (start, top) = (random.between(0.6, 0.85), random.between(1.0, 1.6));
    let (rise, sink) = (random.between(0.3, 0.7), random.between(0.05, 0.3));
    let (drift, swell) = (wander(random, 0.9), wander(random, 2.5));
    let throat = Throat {
        resonances: [(430.0, 1.3, 1.0), (1080.0, 5.0, 0.9), (1800.0, 5.0, 0.12), (3000.0, 4.0, 0.03)],
        top: 1300.0,
        breath: 0.05,
        rough: 0.01,
        shudder: (9.0, 0.12),
    };
    let dry = cry(random, length, &throat, |t| {
        let up = envelope(t, length * 2.0, rise, 0.1);
        let along = ((t - rise) / (length - rise)).max(0.0);
        // It settles from the top, and drops away as it runs out of breath.
        let settle = (top - 1.0) * (-along * 3.0).exp();
        let drop = 0.25 * ((along - 0.85) / 0.15).max(0.0).powi(2);
        let bend = start + (1.0 + settle - start) * up - sink * along - drop;
        Moment {
            pitch: pitch * bend * (1.0 + 0.012 * drift(t)),
            gain: envelope(t, length, 0.3, 0.9) * (0.8 + 0.25 * swell(t)),
            open: 0.85 + 0.2 * up - 0.1 * along,
        }
    });
    // It echoes off the forest, duller each time.
    let mut out = silence(length + 1.8);
    add(&mut out, 0.0, &dry, 1.0);
    let mut dull = Filter::new(RATE, 900.0, 0.7);
    let echo: Vec<f32> = dry.iter().map(|&x| dull.split(x)[0]).collect();
    for i in 0..14 {
        let delay = 0.06 + 1.6 * ((i as f32 + random.between(0.0, 1.0)) / 14.0).powf(1.4);
        add(&mut out, delay, &echo, 0.22 * (-delay * 1.8).exp());
    }
    out
}

/// A rough sound: separate pulses, shaped by a throat, or by a hinge.
fn rasp(
    random: &mut Random,
    length: f32,
    resonances: [(f32, f32); 3],
    noise: f32,
    pulses: impl Fn(f32) -> f32,
) -> Vec<f32> {
    let mut filters = resonances.map(|(f, sharpness)| Filter::new(RATE, f, sharpness));
    let (mut phase, mut jitter) = (0.0, 1.0);
    each(length, |t| {
        phase += pulses(t) * jitter / RATE;
        if phase >= 1.0 {
            phase -= 1.0;
            jitter = random.between(0.8, 1.2);
        }
        let pulse = (-phase * 9.0).exp();
        let x = pulse - 0.11 + noise * random.next() * pulse;
        let mut gain = 1.0;
        let mut sum = 0.0;
        for filter in &mut filters {
            sum += filter.split(x)[1] * gain;
            gain *= 0.7;
        }
        sum
    })
}

fn growl(random: &mut Random) -> Vec<f32> {
    let length = random.between(1.7, 2.6);
    let pitch = random.between(82.0, 105.0);
    let swell = wander(random, 2.0);
    let throat = Throat {
        resonances: [(190.0, 1.5, 1.0), (480.0, 3.0, 1.0), (930.0, 6.0, 2.4), (2500.0, 3.0, 0.12)],
        top: 2200.0,
        breath: 0.9,
        rough: 0.6,
        shudder: (random.between(23.0, 29.0), 0.85),
    };
    cry(random, length, &throat, |t| Moment {
        pitch: pitch * (0.9 + 0.2 * (t / length * PI).sin() + 0.06 * swell(t)),
        gain: envelope(t, length, 0.35, 0.5) * (0.8 + 0.3 * swell(t)),
        // It bares its teeth.
        open: 0.9 + 0.2 * (t / length * PI).sin(),
    })
}

/// Deeper than a wolf's. It swells to a roar, and ends in a groan.
fn bear_growl(random: &mut Random) -> Vec<f32> {
    let length = random.between(1.7, 2.5);
    let pitch = random.between(98.0, 120.0);
    let swell = wander(random, 4.0);
    let throat = Throat {
        resonances: [(170.0, 1.2, 1.0), (430.0, 2.5, 1.3), (950.0, 3.0, 1.5), (2300.0, 3.0, 0.15)],
        top: 2600.0,
        breath: 1.7,
        rough: 0.75,
        shudder: (random.between(13.0, 18.0), 0.45),
    };
    let peak = random.between(0.3, 0.45);
    let mut out = cry(random, length, &throat, |t| {
        let along = t / length;
        let roar = envelope(along, peak * 2.3, peak, peak * 1.3);
        Moment {
            pitch: pitch * (0.7 + 0.45 * roar + 0.06 * swell(t)),
            gain: envelope(t, length, 0.2, 0.7) * (0.3 + 0.7 * roar) * (0.75 + 0.45 * swell(t)),
            open: 0.75 + 0.4 * roar,
        }
    });
    // As loud as its throat can be.
    normalize(&mut out);
    out.iter_mut().for_each(|x| *x = (*x * 3.0).tanh());
    out
}

/// Breath, through a big nose.
fn puff(random: &mut Random, length: f32, frequency: f32) -> Vec<f32> {
    let mut filters = [(1.0, 2.0), (2.7, 1.5)].map(|(f, sharpness)| Filter::new(RATE, frequency * f, sharpness));
    each(length, |t| {
        let x = random.next();
        let [low, high] = [0, 1].map(|i| filters[i].split(x)[1]);
        (low + 0.4 * high) * envelope(t, length, length * 0.15, length * 0.8)
    })
}

/// Hard breaths out, with a softer one in after each.
fn huff(random: &mut Random) -> Vec<f32> {
    let count = 2 + (random.between(0.0, 1.99) as usize);
    let mut out = silence(2.4);
    let mut at = 0.0;
    for i in 0..count {
        let length = random.between(0.26, 0.36);
        let size = random.between(0.9, 1.1);
        let mut filters = [(260.0, 1.2), (780.0, 2.5), (1500.0, 2.0), (3200.0, 1.0)]
            .map(|(f, sharpness)| Filter::new(RATE, f * size, sharpness));
        let mut dull = Filter::new(RATE, 1900.0, 0.7);
        let flutter = wander(random, 55.0);
        let breath = each(length, |t| {
            let x = random.next();
            let [chest, mouth, teeth, hiss] = [0, 1, 2, 3].map(|i| filters[i].split(x)[1]);
            let hard = envelope(t, length, 0.025, length * 0.9);
            // The hiss is only where it's hardest.
            let x = 0.9 * chest + 1.2 * mouth + 0.5 * teeth + 0.3 * hiss * hard;
            dull.split(x)[0] * hard * (1.0 + 0.45 * flutter(t))
        });
        add(&mut out, at, &breath, 1.0 - 0.15 * i as f32);
        add(&mut out, at, &thump(70.0, 0.03), 0.12);
        at += length + random.between(0.04, 0.08);
        let length = random.between(0.22, 0.3);
        let mut filter = Filter::new(RATE, 1150.0 * size, 2.5);
        let breath = each(length, |t| filter.split(random.next())[1] * envelope(t, length, length * 0.6, length * 0.3));
        add(&mut out, at, &breath, 0.22);
        at += length + random.between(0.02, 0.1);
    }
    out.truncate(((at + 0.2) * RATE) as usize);
    out
}

/// A deer's throat.
const DEER: [(f32, f32); 3] = [(520.0, 4.0), (1250.0, 5.0), (2500.0, 4.0)];

/// Short and hoarse, with a snort.
fn bark(random: &mut Random) -> Vec<f32> {
    let pitch = random.between(230.0, 280.0);
    let length = 0.24;
    let mut out = silence(0.5);
    let mut cry = rasp(random, length, DEER, 0.8, |t| pitch * (1.15 - 0.5 * t / length));
    for (i, x) in cry.iter_mut().enumerate() {
        *x *= envelope(i as f32 / RATE, length, 0.015, 0.16);
    }
    add(&mut out, 0.0, &cry, 1.0);
    add(&mut out, 0.05, &puff(random, 0.35, 1100.0), 0.35);
    out
}

fn grunt(random: &mut Random) -> Vec<f32> {
    let (length, pitch) = (random.between(0.25, 0.4), random.between(75.0, 95.0));
    let mut out = rasp(random, length, [(350.0, 3.0), (900.0, 4.0), (1800.0, 4.0)], 0.6, |t| pitch * (1.1 - 0.4 * t));
    for (i, x) in out.iter_mut().enumerate() {
        *x *= envelope(i as f32 / RATE, length, 0.05, 0.15);
    }
    out
}

/// A long roar that rises and falls off.
fn bellow(random: &mut Random) -> Vec<f32> {
    let length = random.between(1.8, 2.6);
    let pitch = random.between(105.0, 130.0);
    let mut dry = rasp(random, length, DEER, 0.5, |t| pitch * (0.75 + 0.5 * (t / length * PI).sin()));
    for (i, x) in dry.iter_mut().enumerate() {
        *x *= envelope(i as f32 / RATE, length, 0.3, 0.8);
    }
    let mut out = silence(length + 0.6);
    for (delay, gain) in [(0.0, 1.0), (0.21, 0.25), (0.37, 0.15), (0.55, 0.1)] {
        add(&mut out, delay, &dry, gain);
    }
    out
}

/// A flat tail on water.
fn slap(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.9);
    let mut filter = Filter::new(RATE, 1500.0, 0.6);
    let smack = each(0.15, |t| filter.split(random.next())[1] * (-t * 60.0).exp());
    add(&mut out, 0.0, &smack, 1.6);
    add(&mut out, 0.0, &thump(110.0, 0.05), 1.0);
    add(&mut out, 0.04, &splash(random, 0.5, 14), 0.5);
    out
}

/// One sharp cry, and often a weaker one after it.
fn yelp(random: &mut Random) -> Vec<f32> {
    let pitch = random.between(920.0, 1200.0);
    let mut out = silence(0.95);
    let mut at = 0.0;
    for i in 0..1 + (random.between(0.0, 2.99) as usize).min(1) {
        let first = i == 0;
        let length = if first { random.between(0.2, 0.28) } else { random.between(0.15, 0.2) };
        let pitch = if first { pitch } else { pitch * random.between(0.75, 0.85) };
        let throat = Throat {
            resonances: [(1050.0, 1.5, 1.0), (2300.0, 3.0, 0.9), (3900.0, 3.0, 0.35), (6000.0, 3.0, 0.12)],
            top: 3500.0,
            breath: 0.5,
            rough: 0.12,
            shudder: (60.0, 0.25),
        };
        let note = cry(random, length, &throat, |t| {
            let along = t / length;
            // Up in an instant, and down more slowly.
            let up = 1.0 - (-along * 9.0).exp();
            Moment {
                pitch: pitch * (0.6 + 0.55 * up - 0.4 * (along - 0.4).max(0.0)),
                gain: envelope(t, length, 0.025, length * 0.5),
                open: 0.8 + 0.25 * up - 0.2 * along,
            }
        });
        add(&mut out, at, &note, if first { 1.0 } else { 0.5 });
        // Off the trees.
        add(&mut out, at + 0.07, &note, 0.07);
        add(&mut out, at + 0.13, &note, 0.04);
        at += length + random.between(0.1, 0.16);
    }
    out
}

fn wings(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.1);
    for i in 0..12 {
        // Slower and farther off.
        let along = i as f32 / 12.0;
        add(&mut out, 0.06 * i as f32 + 0.2 * along * along, &swish(random, 0.06, 700.0), 1.0 - 0.8 * along);
    }
    out
}

/// A few whistles.
fn jay_call(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.8);
    let pitch = random.between(2100.0, 2700.0);
    for i in 0..2 + (random.between(0.0, 1.99) as usize) {
        let (length, pitch) = (random.between(0.09, 0.15), pitch * random.between(0.9, 1.1));
        let note =
            voice(random, length, 0.3, |t| (pitch * (1.15 - 0.4 * t / length), envelope(t, length, 0.015, 0.06)));
        add(&mut out, 0.2 * i as f32, &note, 1.0);
    }
    out
}

/// Low clucks, faster and faster, and two long ones at the end.
fn grouse_call(random: &mut Random) -> Vec<f32> {
    let mut out = silence(2.4);
    let pitch = random.between(480.0, 580.0);
    let clucks = 6 + random.between(0.0, 2.99) as usize;
    let mut at = 0.0;
    for i in 0..clucks + 2 {
        let last = i >= clucks;
        let length = if last { 0.2 } else { 0.07 };
        let bend = if last { 0.5 } else { 0.25 };
        let note = voice(random, length, 0.8, |t| {
            let along = t / length;
            (pitch * (0.9 + bend * (along * PI).sin()), envelope(t, length, 0.01, length * 0.6))
        });
        add(&mut out, at, &note, if last { 1.0 } else { 0.6 + 0.05 * i as f32 });
        at += if last { 0.28 } else { 0.19 - 0.09 * i as f32 / clucks as f32 };
    }
    out
}

/// Harsh, two or three times.
fn jay_scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.4);
    let pitch = random.between(260.0, 330.0);
    let throat = [(1700.0, 3.0), (2800.0, 4.0), (4100.0, 4.0)];
    for i in 0..2 + (random.between(0.0, 1.99) as usize) {
        let length = random.between(0.26, 0.34);
        let mut scream = rasp(random, length, throat, 1.6, |t| pitch * (1.15 - 0.35 * t / length));
        for (i, x) in scream.iter_mut().enumerate() {
            *x *= envelope(i as f32 / RATE, length, 0.02, 0.1);
        }
        add(&mut out, 0.4 * i as f32, &scream, 1.0);
    }
    out
}

/// A whistle that's nearly pure, from one frequency to another.
fn whistle(length: f32, from: f32, to: f32) -> Vec<f32> {
    let mut phase = 0.0;
    each(length, |t| {
        phase = (phase + (from + (to - from) * t / length) / RATE) % 1.0;
        let tone = (phase * TAU).sin() + 0.12 * (phase * 2.0 * TAU).sin();
        tone * envelope(t, length, 0.2 * length, 0.5 * length)
    })
}

/// Each variant is a song of its own.
fn song(variant: usize, random: &mut Random) -> Vec<f32> {
    // How long each note is, until the next, from which frequency to which, and how loud.
    let mut notes: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    match variant {
        // Two notes in turn, high and low.
        0 => {
            for _ in 0..5 {
                notes.push((0.12, 0.16, 4700.0, 4500.0, 0.8));
                notes.push((0.16, 0.22, 3500.0, 3400.0, 1.0));
            }
        }
        // It goes down, ever slower.
        1 => {
            for i in 0..15 {
                let along = i as f32 / 14.0;
                let pitch = 5600.0 - 2600.0 * along + random.between(-150.0, 150.0);
                let loud = 0.4 + 0.6 * (along * PI).sin();
                notes.push((0.07 + 0.06 * along, 0.1 + 0.08 * along, pitch * 1.12, pitch * 0.92, loud));
            }
        }
        // A few slow whistles, and a trill.
        2 => {
            for pitch in [2900.0, 3500.0, 3100.0] {
                notes.push((0.24, 0.32, pitch, pitch * 1.03, 1.0));
            }
            for _ in 0..16 {
                notes.push((0.035, 0.048, 5000.0, 4100.0, 0.7));
            }
        }
        // A twitter, up and down.
        _ => {
            for _ in 0..4 {
                let pitch = random.between(3200.0, 4800.0);
                for _ in 0..random.between(2.0, 5.9) as usize {
                    let (from, to) = (random.between(0.85, 1.2), random.between(0.85, 1.2));
                    notes.push((0.08, 0.1, pitch * from, pitch * to, random.between(0.6, 1.0)));
                }
                notes.push((0.0, random.between(0.08, 0.2), pitch, pitch, 0.0));
            }
        }
    }
    let mut out = silence(notes.iter().map(|n| n.1).sum::<f32>() + 0.5);
    let mut at = 0.0;
    for (length, next, from, to, gain) in notes {
        let note = whistle(length, from, to);
        // With a bit of an echo off the woods.
        for (delay, share) in [(0.0, 1.0), (0.11, 0.14), (0.23, 0.08)] {
            add(&mut out, at + delay, &note, gain * share);
        }
        at += next;
    }
    out
}

/// Two notes, the second higher.
fn honk(random: &mut Random) -> Vec<f32> {
    let (length, low) = (random.between(0.3, 0.42), random.between(330.0, 400.0));
    let (breaks, high) = (length * random.between(0.25, 0.4), low * random.between(1.35, 1.6));
    let dry = voice(random, length, 0.5, |t| {
        let up = ((t - breaks) / 0.02).clamp(0.0, 1.0);
        (low + (high - low) * up - 120.0 * (t - breaks).max(0.0), envelope(t, length, 0.02, 0.1) * (0.6 + 0.4 * up))
    });
    // Through its nose.
    let mut nose = Filter::new(RATE, 1150.0, 2.5);
    let dry: Vec<f32> = dry.into_iter().map(|x| (x * 2.5).tanh()).map(|x| x * 0.4 + nose.split(x)[1]).collect();
    let mut out = silence(length + 0.6);
    for (delay, gain) in [(0.0, 1.0), (0.17, 0.12), (0.34, 0.07)] {
        add(&mut out, delay, &dry, gain);
    }
    out
}

/// A few bees, each at its own pitch, which wavers.
fn buzz(random: &mut Random) -> Vec<f32> {
    let length = 2.6;
    let mut out = silence(length);
    for _ in 0..4 {
        let (pitch, wavers, at) = (random.between(190.0, 260.0), random.between(1.0, 3.0), random.between(0.0, 6.0));
        let bee = voice(random, length, 0.6, |t| {
            let wave = (t * wavers * 2.0 * PI + at).sin();
            (pitch * (1.0 + 0.05 * wave), envelope(t, length, 0.8, 0.9) * (0.7 + 0.3 * wave))
        });
        add(&mut out, 0.0, &bee, 0.5);
    }
    out
}

/// Deep: one, a pause, and a few quick ones.
fn hoot(random: &mut Random) -> Vec<f32> {
    let mut out = silence(3.2);
    let pitch = random.between(290.0, 340.0);
    for (at, length, gain) in [(0.0, 0.45, 0.9), (0.95, 0.16, 0.6), (1.2, 0.18, 0.7), (1.5, 0.6, 1.0)] {
        let note = voice(random, length, 0.1, |t| {
            (pitch * (1.0 + 0.06 * (t / length * PI).sin() - 0.04 * t / length), envelope(t, length, 0.06, 0.12))
        });
        // It echoes off the forest.
        for (delay, echo) in [(0.0, 1.0), (0.21, 0.2), (0.4, 0.1)] {
            add(&mut out, at + delay, &note, gain * echo);
        }
    }
    out
}

/// Shrill yelps, falling.
fn scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(2.6);
    let (pitch, count) = (random.between(1500.0, 1800.0), 5 + (random.between(0.0, 2.99) as usize));
    for i in 0..count {
        let (length, along) = (random.between(0.14, 0.18), i as f32 / count as f32);
        let pitch = pitch * (1.1 - 0.25 * along);
        let note = voice(random, length, 0.5, |t| {
            (pitch * (0.8 + 0.45 * (t / length * PI).sin() - 0.15 * t / length), envelope(t, length, 0.02, 0.08))
        });
        add(&mut out, 0.27 * i as f32, &note, 1.0 - 0.4 * along);
    }
    out
}

fn bite(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.6);
    add(&mut out, 0.0, &rasp(random, 0.14, [(400.0, 2.0), (1100.0, 3.0), (2600.0, 3.0)], 1.5, |_| 85.0), 0.8);
    add(&mut out, 0.1, &knock(random, 900.0, 0.01), 0.7);
    add(&mut out, 0.1, &thump(85.0, 0.06), 1.0);
    add(&mut out, 0.1, &swish(random, 0.14, 1200.0), 0.6);
    out
}

/// Something's chewed a few times.
fn eat(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.8);
    for i in 0..3 {
        let chew = crunch(random, 0.09, 22, (500.0, 2200.0), 0.005);
        add(&mut out, 0.2 * i as f32 + random.between(0.0, 0.03), &chew, 1.0 - 0.2 * i as f32);
    }
    out
}

/// A handle breaks.
fn snap(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.4);
    let pitch = random.between(380.0, 460.0);
    add(&mut out, 0.0, &knock(random, pitch, 0.02), 1.0);
    add(&mut out, 0.02, &crunch(random, 0.12, 25, (900.0, 4000.0), 0.005), 0.9);
    out
}

/// Leather rips, seam by seam.
fn tear(random: &mut Random) -> Vec<f32> {
    let length = 0.5;
    let mut out = silence(length + 0.2);
    let seams = crunch(random, length, (length * 260.0) as usize, (900.0, 3200.0), 0.004);
    add(&mut out, 0.0, &seams, 1.0);
    add(&mut out, 0.0, &swish(random, length, 1800.0), 0.4);
    out
}

/// The string twangs, and the arrow whooshes off.
fn shoot(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.4);
    let pitch = random.between(130.0, 150.0);
    let twang = each(0.3, |t| {
        let hum = |n: f32| (t * pitch * n * TAU).sin() * (-t * 10.0 * n).exp() / n;
        (hum(1.0) + hum(2.0) + hum(3.0)) * envelope(t, 0.3, 0.003, 0.1)
    });
    add(&mut out, 0.0, &twang, 0.8);
    add(&mut out, 0.01, &swish(random, 0.2, 1800.0), 0.8);
    out
}

fn strike(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.4);
    add(&mut out, 0.0, &thump(110.0, 0.05), 1.0);
    add(&mut out, 0.0, &swish(random, 0.07, 1100.0), 1.0);
    out
}

fn door(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.6);
    let pitch = random.between(75.0, 100.0);
    let hinge = [(620.0, 8.0), (1250.0, 10.0), (2300.0, 8.0)];
    let mut creak = rasp(random, 0.3, hinge, 0.2, |t| pitch * (1.0 + 2.0 * t));
    for (i, x) in creak.iter_mut().enumerate() {
        *x *= envelope(i as f32 / RATE, 0.3, 0.08, 0.1);
    }
    add(&mut out, 0.0, &creak, 0.5);
    add(&mut out, 0.28, &knock(random, 150.0, 0.04), 0.8);
    out
}

/// A door against its frame, with its latch rattling.
fn door_knock(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.5);
    let pitch = random.between(120.0, 160.0);
    add(&mut out, 0.0, &knock(random, pitch, 0.045), 1.0);
    add(&mut out, 0.0, &thump(70.0, 0.05), 0.6);
    let mut at = 0.02;
    for gain in [0.35, 0.22, 0.12] {
        at += random.between(0.03, 0.06);
        let pitch = random.between(900.0, 1300.0);
        add(&mut out, at, &knock(random, pitch, 0.01), gain);
    }
    out
}

/// A trunk that bends: slow at first, then faster as it gives.
fn groan(random: &mut Random) -> Vec<f32> {
    let length = random.between(0.9, 2.0);
    let (from, to) = (random.between(16.0, 24.0), random.between(34.0, 60.0));
    let size = random.between(0.8, 1.25);
    let grain = [(210.0 * size, 9.0), (430.0 * size, 11.0), (980.0 * size, 9.0)];
    let uneven = wander(random, 2.0);
    let mut out = rasp(random, length, grain, 0.15, |t| {
        let along = t / length;
        (from + (to - from) * along * along) * (1.0 + 0.2 * uneven(t))
    });
    for (i, x) in out.iter_mut().enumerate() {
        *x *= envelope(i as f32 / RATE, length, length * 0.4, length * 0.35);
    }
    out
}

/// How long the sound of wind in a gap is before it repeats, in seconds.
const WHISTLE: f32 = 9.0;

/// Wind in a gap in a wall.
pub fn gap() -> Vec<f32> {
    let mut random = Random::new(0x3157);
    let overlap = (0.5 * RATE) as usize;
    let tones = [(640.0, 45.0, 1.0), (1290.0, 40.0, 0.35), (1950.0, 30.0, 0.12)];
    let mut filters = tones.map(|(f, sharpness, _)| Filter::new(RATE, f, sharpness));
    let mut breath = Filter::new(RATE, 900.0, 0.7);
    let (bend, swell) = (wander(&mut random, 0.8), wander(&mut random, 1.7));
    let mut i = 0;
    let mut out = each(WHISTLE + 0.5, |t| {
        if i % 64 == 0 {
            for (filter, (f, sharpness, _)) in filters.iter_mut().zip(tones) {
                filter.tune(RATE, f * (1.0 + 0.06 * bend(t)), sharpness);
            }
        }
        i += 1;
        let x = random.next();
        // The sharper a filter, the less gets through it.
        let heard =
            filters.iter_mut().zip(tones).map(|(f, (_, sharpness, gain))| f.split(x)[1] * gain * sharpness.sqrt());
        (heard.sum::<f32>() + 0.3 * breath.split(x)[1]) * (0.75 + 0.25 * swell(t))
    });
    join_ends(&mut out, overlap);
    normalize(&mut out);
    out
}

/// What's past the end goes over into the beginning, so that it can repeat.
fn join_ends(out: &mut Vec<f32>, overlap: usize) {
    let length = out.len() - overlap;
    for i in 0..overlap {
        let t = i as f32 / overlap as f32;
        // Noises that aren't alike are as loud together this way.
        out[i] = out[i] * t.sqrt() + out[length + i] * (1.0 - t).sqrt();
    }
    out.truncate(length);
}

/// Wood groans, and anything else crackles.
fn creak(material: Material, random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.9);
    if material == Material::Wood {
        let pitch = random.between(28.0, 42.0);
        let grain = [(260.0, 7.0), (540.0, 9.0), (1300.0, 8.0)];
        let mut groan = rasp(random, 0.55, grain, 0.3, |t| pitch * (1.0 + 0.8 * t));
        for (i, x) in groan.iter_mut().enumerate() {
            *x *= envelope(i as f32 / RATE, 0.55, 0.12, 0.2);
        }
        add(&mut out, 0.0, &groan, 0.8);
        add(&mut out, random.between(0.2, 0.5), &knock(random, 420.0, 0.02), 0.4);
    } else {
        add(&mut out, 0.0, &crunch(random, 0.5, 30, (300.0, 2500.0), 0.008), 0.7);
        add(&mut out, 0.0, &thump(55.0, 0.06), 0.5);
    }
    out
}

fn tree_falls(random: &mut Random) -> Vec<f32> {
    // It hits the ground when the sim says a tree on level ground does.
    let mut out = silence(2.8);
    for _ in 0..9 {
        let (at, frequency) = (random.between(0.0, 0.9), random.between(250.0, 600.0));
        add(&mut out, at, &knock(random, frequency, 0.025), random.between(0.2, 0.6));
    }
    // It rushes down faster and faster.
    let mut filter = Filter::new(RATE, 1800.0, 0.7);
    let rush = each(1.5, |t| filter.split(random.next())[1] * (t / 1.4).powi(3).min(1.0) * envelope(t, 1.5, 0.1, 0.1));
    add(&mut out, 0.0, &rush, 0.9);
    add(&mut out, 1.4, &thump(48.0, 0.16), 1.6);
    add(&mut out, 1.4, &crunch(random, 0.7, 160, (800.0, 6000.0), 0.006), 0.8);
    out
}

/// A long breath of air, as leather folds up.
fn pump(random: &mut Random) -> Vec<f32> {
    let mut out = silence(0.55);
    add(&mut out, 0.0, &crunch(random, 0.12, 14, (300.0, 900.0), 0.008), 0.25);
    add(&mut out, 0.03, &puff(random, 0.5, 420.0), 1.0);
    out
}

/// Seconds that a fire burns before it repeats.
const FIRE: f32 = 9.0;

pub fn fire() -> Vec<f32> {
    let mut random = Random::new(0xF12E);
    let length = (FIRE * RATE) as usize;
    let mut out = vec![0.0; length];
    let mut low = Filter::new(RATE, 160.0, 0.7);
    let mut body = Filter::new(RATE, 480.0, 0.7);
    // Once around first, so that the end goes over into the beginning.
    for i in 0..length * 2 {
        let t = i as f32 / RATE / FIRE * TAU;
        let flicker = 0.7 + 0.2 * (t * 7.0).sin() + 0.1 * (t * 31.0).sin();
        let x = random.next();
        out[i % length] = (low.split(x)[0] * 0.9 + body.split(x)[1] * 0.12) * flicker;
    }
    // That seam is still a jump from one noise to another, but for a moment only.
    for i in 0..600 {
        let gain = i as f32 / 600.0;
        out[i] *= gain;
        out[length - 1 - i] *= gain;
    }
    for i in 0..110 {
        let (at, gain) = (random.between(0.0, FIRE - 0.1), random.between(0.1, 1.0).powi(3));
        let decay = random.between(0.001, 0.004);
        let mut crack = crunch(&mut random, 0.006, 3, (1200.0, 6000.0), decay);
        if i % 12 == 0 {
            crack = crunch(&mut random, 0.05, 8, (700.0, 3500.0), 0.005);
        }
        add(&mut out, at, &crack, gain * 1.4);
    }
    normalize(&mut out);
    out
}

/// Seconds that water runs before it repeats.
const WATER: f32 = 7.0;

/// Many bubbles, over a soft rush.
pub fn water() -> Vec<f32> {
    let mut random = Random::new(0x3A7E);
    let overlap = (0.5 * RATE) as usize;
    let mut filter = Filter::new(RATE, 750.0, 0.6);
    let mut out = each(WATER + 0.5, |_| filter.split(random.next())[1] * 0.22);
    for _ in 0..(WATER * 70.0) as usize {
        let (at, frequency) = (random.between(0.0, WATER + 0.3), random.between(0.0, 1.0).powi(2) * 1300.0 + 350.0);
        let (decay, gain) = (random.between(25.0, 60.0), random.between(0.15, 1.0).powi(2) * 0.4);
        let rise = random.between(1.0, 5.0);
        let bubble = each(0.18, |t| {
            (t * frequency * (1.0 + rise * t) * TAU).sin() * (-t * decay).exp() * envelope(t, 0.18, 0.004, 0.05)
        });
        add(&mut out, at, &bubble, gain);
    }
    join_ends(&mut out, overlap);
    normalize(&mut out);
    out
}

/// To a peak of 1.
fn normalize(sound: &mut [f32]) {
    let peak = sound.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    sound.iter_mut().for_each(|x| *x /= peak.max(1e-6));
}

pub fn all() -> Vec<Sound> {
    use Sound::*;
    let mut all = vec![
        TreeFalls, Door, Knock, Groan, Pump, Tear, Throw, Shoot, Plop, Dip, Strike, Bite, Eat, Snap, Howl, Growl, Yelp,
        Wings, JayCall, GrouseCall, JayScream, Hoot, Scream, Song, Honk, Buzz,
    ];
    all.extend([BearGrowl, Huff, Bark, Grunt, Bellow, Slap]);
    for m in Material::ALL {
        all.extend([Step(m), Land(m), Paw(m), Dig(m), Break(m), Place(m), PickUp(m), Creak(m)]);
    }
    all
}

pub fn make(sound: Sound, variant: usize) -> Vec<f32> {
    let random = &mut Random::new(variant as u32 * 7919 + 17);
    let mut out = match sound {
        Sound::Step(m) => touch(m, 0.5, random),
        Sound::Land(m) => touch(m, 1.1, random),
        Sound::Paw(m) => touch(m, 0.3, random),
        Sound::Dig(m) => touch(m, 0.7, random),
        Sound::Break(m) => touch(m, 1.5, random),
        Sound::Place(m) => touch(m, 0.9, random),
        Sound::PickUp(m) => pick_up(m, random),
        Sound::Creak(m) => creak(m, random),
        Sound::TreeFalls => tree_falls(random),
        Sound::Door => door(random),
        Sound::Knock => door_knock(random),
        Sound::Groan => groan(random),
        Sound::Pump => pump(random),
        Sound::Tear => tear(random),
        Sound::Throw => swish(random, 0.16, 900.0),
        Sound::Shoot => shoot(random),
        Sound::Plop => splash(random, 0.15, 3),
        Sound::Dip => splash(random, 0.3, 8),
        Sound::Strike => strike(random),
        Sound::Bite => bite(random),
        Sound::Eat => eat(random),
        Sound::Snap => snap(random),
        Sound::Howl => howl(random),
        Sound::Growl => growl(random),
        Sound::Yelp => yelp(random),
        Sound::BearGrowl => bear_growl(random),
        Sound::Huff => huff(random),
        Sound::Bark => bark(random),
        Sound::Grunt => grunt(random),
        Sound::Bellow => bellow(random),
        Sound::Slap => slap(random),
        Sound::Wings => wings(random),
        Sound::JayCall => jay_call(random),
        Sound::GrouseCall => grouse_call(random),
        Sound::JayScream => jay_scream(random),
        Sound::Hoot => hoot(random),
        Sound::Scream => scream(random),
        Sound::Song => song(variant, random),
        Sound::Honk => honk(random),
        Sound::Buzz => buzz(random),
    };
    normalize(&mut out);
    out
}

/// How loud it is close by, up to 1, and how many blocks away it can just not be heard anymore.
pub fn loudness(sound: Sound) -> (f32, f32) {
    match sound {
        Sound::Step(Material::Snow) => (0.3, 20.0),
        Sound::Step(_) => (0.2, 20.0),
        Sound::Land(_) => (0.45, 20.0),
        Sound::Paw(_) => (0.3, 18.0),
        Sound::Dig(_) => (0.4, 32.0),
        Sound::Break(_) => (0.6, 32.0),
        Sound::Place(_) => (0.5, 32.0),
        Sound::PickUp(_) => (0.5, 16.0),
        Sound::Creak(_) => (0.6, 32.0),
        Sound::TreeFalls => (0.95, 80.0),
        Sound::Door => (0.4, 32.0),
        Sound::Knock => (0.75, 40.0),
        Sound::Groan => (0.9, 48.0),
        Sound::Pump => (0.35, 24.0),
        Sound::Tear => (0.6, 16.0),
        Sound::Throw => (0.4, 32.0),
        Sound::Shoot => (0.4, 32.0),
        Sound::Plop => (0.3, 24.0),
        Sound::Dip => (0.5, 32.0),
        Sound::Strike => (0.6, 32.0),
        Sound::Bite => (0.9, 32.0),
        Sound::Eat => (0.5, 16.0),
        Sound::Snap => (0.6, 16.0),
        Sound::Howl => (0.8, 130.0),
        Sound::Growl => (0.7, 40.0),
        Sound::Yelp => (0.5, 60.0),
        Sound::BearGrowl => (0.6, 50.0),
        Sound::Huff => (0.5, 45.0),
        Sound::Bark => (0.6, 80.0),
        Sound::Grunt => (0.35, 45.0),
        Sound::Bellow => (0.7, 90.0),
        Sound::Slap => (0.9, 80.0),
        Sound::Wings => (0.4, 30.0),
        Sound::JayCall => (0.45, 120.0),
        Sound::GrouseCall => (0.5, 120.0),
        Sound::JayScream => (0.75, 130.0),
        Sound::Hoot => (0.6, 140.0),
        Sound::Scream => (0.5, 160.0),
        Sound::Song => (0.3, 80.0),
        Sound::Honk => (0.6, 240.0),
        Sound::Buzz => (0.2, 18.0),
    }
}

/// All of them, made once.
pub struct Library {
    sounds: HashMap<Sound, Vec<Arc<[f32]>>>,
    pub fire: Arc<[f32]>,
    pub water: Arc<[f32]>,
    pub gap: Arc<[f32]>,
}

impl Library {
    pub fn new() -> Self {
        let variants = |sound| (0..VARIANTS).map(|i| make(sound, i).into()).collect();
        let sounds = all().into_iter().map(|sound| (sound, variants(sound))).collect();
        Self { sounds, fire: fire().into(), water: water().into(), gap: gap().into() }
    }

    pub fn get(&self, sound: Sound, variant: usize) -> Arc<[f32]> {
        self.sounds[&sound][variant % VARIANTS].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_start_and_end_quietly() {
        let check = |name: String, samples: &[f32]| {
            assert!(samples.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name}");
            assert!(samples.iter().any(|x| x.abs() > 0.99), "{name}");
            // Or it would click.
            assert!(samples.last().unwrap().abs() < 0.03, "{name} ends at {:?}", samples.last());
        };
        for (sound, i) in all().into_iter().flat_map(|s| (0..VARIANTS).map(move |i| (s, i))) {
            check(format!("{sound:?}"), &make(sound, i));
        }
        check("fire".into(), &fire());
        // It goes on from its end to its beginning.
        for sound in [water(), gap()] {
            assert!(sound.iter().all(|x| x.abs() <= 1.0));
            assert!((sound[0] - sound[sound.len() - 1]).abs() < 0.2);
        }
    }

    /// To listen to them: `CLIPS=folder cargo test --release write_clips -- --ignored` writes every sound there.
    #[test]
    #[ignore = "only writes files"]
    fn write_clips() {
        let folder = std::path::PathBuf::from(std::env::var("CLIPS").expect("CLIPS is the folder to write to"));
        std::fs::create_dir_all(&folder).unwrap();
        for (sound, i) in all().into_iter().flat_map(|s| (0..VARIANTS).map(move |i| (s, i))) {
            let data: Vec<u8> =
                make(sound, i).iter().flat_map(|x| ((x * i16::MAX as f32) as i16).to_le_bytes()).collect();
            let rate = RATE as u32;
            let mut wav = Vec::new();
            wav.extend(b"RIFF");
            wav.extend((36 + data.len() as u32).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            wav.extend(rate.to_le_bytes());
            wav.extend((rate * 2).to_le_bytes());
            wav.extend(b"\x02\0\x10\0data");
            wav.extend((data.len() as u32).to_le_bytes());
            wav.extend(data);
            std::fs::write(folder.join(format!("{sound:?}-{i}.wav")), wav).unwrap();
        }
    }
}
