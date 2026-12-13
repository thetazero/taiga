//! The birds' sounds. Pitches, overtones and rhythms are measured from recordings of real birds: of each, the closest
//! that lives in a taiga. Birds' voices are clear: noise in them sounds like static, so there's none but in the wings.

use super::*;
use taiga_sim::animals::Kind;

/// How it changes: values at times, with straight lines between them.
fn along(points: &[(f32, f32)], t: f32) -> f32 {
    let i = points.partition_point(|p| p.0 <= t);
    if i == 0 || i == points.len() {
        return points[i.saturating_sub(1)].1;
    }
    let ((t0, a), (t1, b)) = (points[i - 1], points[i]);
    a + (b - a) * (t - t0) / (t1 - t0)
}

fn decibels(x: f32) -> f32 {
    10.0f32.powf(x / 20.0)
}

/// How loud each overtone is at a time, in decibels. The first is the tone itself.
type Overtones<'a> = [(f32, &'a [f32])];

/// A clear voice, with a frequency for each time. Its times go from 0 to 1, over its whole length.
fn sing(random: &mut Random, length: f32, pitch: impl Fn(f32) -> f32, overtones: &Overtones) -> Vec<f32> {
    const STEP: usize = 32;
    let count = overtones.iter().map(|o| o.1.len()).max().unwrap_or(0);
    // No voice holds quite still.
    let shake = wander(random, 35.0);
    let swells: Vec<_> = (0..count).map(|_| wander(random, 14.0)).collect();
    let gains = |t: f32| -> Vec<f32> {
        let x = t / length;
        let next = overtones.partition_point(|o| o.0 <= x).clamp(1, overtones.len().max(2) - 1);
        let (a, b) = (&overtones[next - 1], &overtones[next.min(overtones.len() - 1)]);
        let part = if b.0 > a.0 { ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
        let at = |of: &[f32], i: usize| of.get(i).copied().unwrap_or(-60.0);
        let level = |i| at(a.1, i) + (at(b.1, i) - at(a.1, i)) * part + 1.5 * swells[i](t);
        // None that are too high to be played.
        let heard = |i: usize| if pitch(x) * (i as f32 + 1.0) < RATE * 0.4 { decibels(level(i)) } else { 0.0 };
        (0..count).map(heard).collect()
    };
    let (mut phase, mut i) = (0.0f32, 0);
    let (mut from, mut to) = (gains(0.0), gains(0.0));
    each(length, |t| {
        if i % STEP == 0 {
            from = std::mem::replace(&mut to, gains(t + STEP as f32 / RATE));
        }
        let part = (i % STEP) as f32 / STEP as f32;
        i += 1;
        phase = (phase + pitch(t / length) * (1.0 + 0.003 * shake(t)) / RATE) % 1.0;
        let tone = |(n, (a, b)): (usize, (&f32, &f32))| (phase * (n as f32 + 1.0) * TAU).sin() * (a + (b - a) * part);
        from.iter().zip(&to).enumerate().map(tone).sum()
    })
}

/// How a throat rings: frequency, how quickly that fades (its width, in Hz), and how loud it is, in decibels.
type Ring = (f32, f32, f32);

/// A voice so low that you hear its separate pulses, each ringing in the throat. Times go from 0 to 1. `uneven` is how
/// much the pulses differ, 0 to 1.
fn rattle<const N: usize>(
    random: &mut Random,
    length: f32,
    uneven: f32,
    pulses: impl Fn(f32) -> f32,
    gain: impl Fn(f32) -> f32,
    throat: impl Fn(f32) -> [Ring; N],
) -> Vec<f32> {
    let mut out = silence(length + 0.04);
    let mut at = 0.0;
    while at < length {
        let x = at / length;
        let loud = gain(x) * (1.0 - uneven * random.between(0.0, 0.6));
        for (frequency, width, level) in throat(x) {
            let ring = each((2.2 / width).min(0.04), |t| {
                // It opens for a moment, rather than with a click.
                (t * frequency * TAU).sin() * (-t * width * PI).exp() * (t * 2500.0).min(1.0)
            });
            add(&mut out, at, &ring, loud * decibels(level));
        }
        at += (1.0 + uneven * 0.3 * random.next()) / pulses(x);
    }
    out
}

/// Fade a sound in and out, in seconds.
fn fade(mut sound: Vec<f32>, attack: f32, release: f32) -> Vec<f32> {
    let length = sound.len() as f32 / RATE;
    sound.iter_mut().enumerate().for_each(|(i, x)| *x *= envelope(i as f32 / RATE, length, attack, release));
    sound
}

/// It's heard in the woods: quietly, it lingers for some seconds. Trees scatter it so much that there are no separate
/// echoes, which would sound like static.
fn in_woods(dry: &[f32], seconds: f32, top: f32, loud: f32) -> Vec<f32> {
    // The delays have no common divisor, so that they don't add up to a tone.
    const DELAYS: [usize; 8] = [1327, 1601, 1871, 2053, 2251, 2399, 2617, 2903];
    let mut lines = DELAYS.map(|n| vec![0.0f32; n]);
    let mut spread = [225, 556, 441, 341].map(|n: usize| vec![0.0f32; n]);
    let mut dull = [0.0f32; 8];
    let keep = 1.0 - (-TAU * top / RATE).exp();
    let fading = DELAYS.map(|n| 0.001f32.powf(n as f32 / RATE / seconds));
    let mut out = silence(dry.len() as f32 / RATE + seconds * 0.8);
    let end = out.len();
    for (i, to) in out.iter_mut().enumerate() {
        let x = dry.get(i).copied().unwrap_or(0.0);
        let mut scattered = x;
        for line in &mut spread {
            let j = i % line.len();
            let late = line[j];
            line[j] = scattered + 0.6 * late;
            scattered = late - 0.6 * line[j];
        }
        let heard: [f32; 8] = std::array::from_fn(|k| {
            dull[k] += keep * (lines[k][i % DELAYS[k]] - dull[k]);
            dull[k] * fading[k]
        });
        // Each gets all of the others back, without getting louder.
        let sum = heard.iter().sum::<f32>() / 4.0;
        for (k, line) in lines.iter_mut().enumerate() {
            line[i % DELAYS[k]] = scattered + heard[k] - sum;
        }
        let tail = heard.iter().zip([1.0, -1.0].iter().cycle()).map(|(a, b)| a * b).sum::<f32>();
        *to = x + loud * tail * ((end - i) as f32 / (0.1 * RATE)).min(1.0);
    }
    out
}

/// Wings that beat in the air: a low flutter, as it flies off.
pub(super) fn wings(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.6);
    let every = random.between(0.098, 0.108);
    let mut at = 0.0f32;
    let mut i = 0;
    while at < 1.35 {
        let far = along(&[(0.0, 0.55), (0.2, 1.0), (0.5, 0.8), (1.0, 0.25), (1.4, 0.08)], at);
        let length = random.between(0.13, 0.16);
        let (mut low, mut lower) =
            (Filter::new(RATE, random.between(270.0, 380.0), 1.6), Filter::new(RATE, 1100.0, 0.6));
        let mut air = Filter::new(RATE, 1300.0, 0.6);
        // The air is torn, rather than hissing evenly.
        let torn = wander(random, 60.0);
        let beat = each(length, |t| {
            let x = random.next();
            let push = envelope(t, length, 0.045, 0.1);
            let body = lower.split(low.split(x)[1])[0];
            (body * 3.6 + air.split(x)[1] * 0.3 * push) * push * (1.0 + 0.5 * torn(t))
        });
        add(&mut out, at, &beat, far * random.between(0.65, 1.0));
        // At first, they hit each other.
        if i < 6 && random.next() > 0.0 {
            let pitch = random.between(800.0, 1100.0);
            let clap = each(0.02, |t| (t * pitch * TAU).sin() * (-t * 320.0).exp() * (t * 2500.0).min(1.0));
            add(&mut out, at + random.between(0.02, 0.05), &clap, far * random.between(0.2, 0.4));
        }
        at += every * random.between(0.92, 1.08) * (1.0 + 0.12 * at);
        i += 1;
    }
    out
}

/// A Siberian jay's mew: it yaps, jumps up and sinks slowly.
fn mew(random: &mut Random, pitch: f32) -> Vec<f32> {
    let length = random.between(0.4, 0.5);
    let bend = [
        (0.0, 830.0),
        (0.05, 930.0),
        (0.1, 1045.0),
        (0.14, 1130.0),
        (0.2, 1300.0),
        (0.27, 1370.0),
        (0.34, 1310.0),
        (0.43, 1170.0),
        (0.56, 1030.0),
        (0.7, 890.0),
        (0.85, 790.0),
        (1.0, 735.0),
    ];
    let overtones: &Overtones = &[
        (0.0, &[-32.0, -20.0, -14.0, -10.0, -18.0, -22.0, -28.0, -26.0]),
        (0.06, &[-27.0, -18.0, -9.0, -4.0, -11.0, -21.0, -25.0, -23.0]),
        (0.11, &[-25.0, -8.0, -9.0, -7.0, -12.0, -24.0, -21.0, -24.0]),
        (0.17, &[-25.0, -2.0, -12.0, -20.0, -20.0, -22.0, -25.0, -40.0]),
        (0.28, &[-21.0, -1.0, -4.0, -19.0, -10.0, -19.0, -40.0, -36.0]),
        (0.43, &[-19.0, -2.0, -8.0, -38.0, -28.0, -26.0, -40.0, -50.0]),
        (0.56, &[-22.0, -8.0, -18.0, -38.0, -34.0, -34.0, -45.0, -50.0]),
        (0.72, &[-28.0, -5.0, -12.0, -22.0, -28.0, -23.0, -23.0, -50.0]),
        (0.87, &[-31.0, -11.0, -10.0, -20.0, -32.0, -36.0, -26.0, -50.0]),
        (1.0, &[-38.0, -15.0, -14.0, -25.0, -45.0, -50.0, -36.0, -50.0]),
    ];
    fade(sing(random, length, |x| along(&bend, x) * pitch, overtones), 0.012, 0.09)
}

/// A nearly pure whistle that wobbles.
fn whistle(random: &mut Random, pitch: f32) -> Vec<f32> {
    let length = random.between(0.2, 0.28);
    let mut bend = vec![(0.0, 0.93)];
    bend.extend((1..5).map(|i| (i as f32 / 5.0, random.between(0.965, 1.035))));
    bend.push((1.0, 0.92));
    // Now and then, it breaks up for a moment.
    if random.next() > 0.2 {
        bend[1 + random.between(0.0, 3.99) as usize].1 = 1.1;
    }
    let wobble = wander(random, 22.0);
    let at = |x: f32| along(&bend, x) * pitch * (1.0 + 0.012 * wobble(x * length));
    let overtones: &Overtones =
        &[(0.0, &[-10.0, -40.0]), (0.3, &[0.0, -36.0]), (0.7, &[-1.0, -36.0]), (1.0, &[-12.0, -40.0])];
    fade(sing(random, length, at, overtones), 0.03, 0.06)
}

/// A Siberian jay's: it mews, or whistles.
pub(super) fn jay_call(variant: usize, random: &mut Random) -> Vec<f32> {
    let mut out = silence(3.0);
    let mut at = 0.0;
    let pitch = random.between(0.96, 1.04);
    for i in 0..[2, 4, 1, 5][variant % 4] {
        let pitch = pitch * random.between(0.98, 1.02);
        if variant.is_multiple_of(2) {
            add(&mut out, at, &mew(random, pitch), 1.0 - 0.15 * i as f32);
            at += random.between(0.9, 1.1);
        } else {
            let higher = if i == 1 { 1.12 } else { 1.0 };
            add(&mut out, at, &whistle(random, 1950.0 * pitch * higher), random.between(0.7, 1.0));
            at += random.between(0.36, 0.48);
        }
    }
    out.truncate((at * RATE) as usize);
    in_woods(&out, 0.8, 3500.0, 0.05)
}

/// Harsh, two or three times, the first one longest.
pub(super) fn jay_scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.6);
    let mut at = 0.0;
    let pitch = random.between(1430.0, 1530.0);
    for i in 0..2 + (random.between(0.0, 1.99) as usize) {
        let first = i == 0;
        let length = if first { random.between(0.28, 0.34) } else { random.between(0.18, 0.21) };
        // It's a tone that's forced until it breaks: its pitch jumps about, and settles into a squeal at the end.
        let settles = if first { 0.88 } else { 0.62 };
        let bend = [(0.0, 0.8), (0.2, 0.95), (settles, 0.98), (0.5 + settles / 2.0, 1.04), (1.0, 0.78)];
        let breaks = [(0.0, 1.0), (settles - 0.12, 0.85), (settles + 0.08, 0.1), (1.0, 0.03)];
        let mut jumps = [Filter::new(RATE, 650.0, 0.7), Filter::new(RATE, 650.0, 0.7)];
        let (mut phase, mut beat) = (0.0f32, 0.0f32);
        let scream = each(length, |t| {
            let x = t / length;
            let jump = jumps.iter_mut().fold(random.next(), |x, filter| filter.split(x)[0]);
            phase = (phase + pitch * along(&bend, x) * (1.0 + 0.9 * jump * along(&breaks, x)) / RATE) % 1.0;
            beat = (beat + 145.0 * (1.0 + jump) / RATE) % 1.0;
            let tones = [(1.0, 0.03), (2.0, 1.0), (3.0, 0.3), (4.0, 0.06), (5.0, 0.9), (6.0, 0.2)];
            let voice: f32 = tones.iter().map(|(n, gain)| (phase * n * TAU).sin() * gain).sum();
            voice * (1.0 - 0.35 * along(&breaks, x) * (beat * TAU).cos()) * (0.75 + 0.25 * x)
        });
        add(&mut out, at, &fade(scream, 0.025, 0.03), 1.0);
        at += length + random.between(0.07, 0.11);
    }
    out.truncate((at * RATE) as usize);
    in_woods(&out, 0.6, 4500.0, 0.04)
}

/// A willow grouse's: a bark, clucks that grow out of a quiet trill, and "go-back, go-back".
pub(super) fn grouse_call(variant: usize, random: &mut Random) -> Vec<f32> {
    let mut out = silence(8.0);
    let size = random.between(0.95, 1.05);
    let mut at = 0.0;
    if variant % 4 != 1 {
        // A short one, sometimes, and a long one that sinks.
        if variant.is_multiple_of(4) {
            let bend = [(0.0, 305.0), (0.25, 310.0), (0.5, 366.0), (0.7, 360.0), (1.0, 285.0)];
            let overtones: &Overtones = &[
                (0.0, &[-38.0, -24.0, -10.0, -20.0, -27.0, -30.0, -6.0, -15.0, -40.0]),
                (0.25, &[-32.0, -12.0, 0.0, -18.0, -24.0, -12.0, -1.0, -14.0, -33.0]),
                (0.5, &[-22.0, -7.0, -15.0, -21.0, -15.0, -13.0, -24.0, -36.0, -35.0]),
                (0.75, &[-26.0, -8.0, -14.0, -22.0, -18.0, -14.0, -24.0, -36.0, -40.0]),
                (1.0, &[-35.0, -15.0, -24.0, -28.0, -28.0, -19.0, -22.0, -42.0, -47.0]),
            ];
            let bark = sing(random, 0.115, |x| along(&bend, x) * size, overtones);
            add(&mut out, at, &fade(bark, 0.012, 0.035), 0.8);
            at += random.between(0.48, 0.56);
        }
        let bend =
            [(0.0, 390.0), (0.15, 370.0), (0.3, 366.0), (0.5, 335.0), (0.68, 312.0), (0.85, 278.0), (1.0, 262.0)];
        let overtones: &Overtones = &[
            (0.0, &[-38.0, -8.0, -18.0, -24.0, -14.0, -20.0, -28.0, -40.0, -32.0, -44.0]),
            (0.3, &[-25.0, -4.0, -12.0, -16.0, -15.0, -16.0, -20.0, -25.0, -26.0, -36.0]),
            (0.5, &[-30.0, -8.0, -6.0, -13.0, -17.0, -11.0, -7.0, -20.0, -23.0, -22.0]),
            (0.68, &[-36.0, -10.0, -3.0, -15.0, -22.0, -20.0, -4.0, -11.0, -26.0, -32.0]),
            (0.85, &[-42.0, -15.0, 0.0, -18.0, -27.0, -26.0, -14.0, -11.0, -18.0, -34.0]),
            (1.0, &[-45.0, -28.0, -7.0, -21.0, -30.0, -30.0, -20.0, -16.0, -27.0, -44.0]),
        ];
        let long = sing(random, 0.25, |x| along(&bend, x) * size, overtones);
        add(&mut out, at, &fade(long, 0.015, 0.07), 0.9);
        at += 0.27;
    }
    if variant % 4 != 2 {
        // Single pulses, that grow to clucks.
        let clucks = 17 + random.between(0.0, 3.99) as usize;
        for i in 0..clucks {
            let x = i as f32 / (clucks - 1) as f32;
            let length = along(&[(0.0, 0.003), (0.3, 0.008), (0.5, 0.028), (0.65, 0.052), (1.0, 0.07)], x);
            let gain = along(&[(0.0, 0.08), (0.35, 0.12), (0.5, 0.3), (0.85, 1.0), (1.0, 0.65)], x);
            let whole = along(&[(0.3, 0.0), (0.6, 1.0)], x);
            let cluck = rattle(
                random,
                length,
                0.08,
                |t| (280.0 - 75.0 * whole * (1.0 - t)) * size,
                |t| 1.0 - whole * (1.0 - along(&[(0.0, 0.3), (0.45, 0.6), (0.7, 1.0), (1.0, 0.35)], t)),
                |t| {
                    let open = 1.0 - whole * (1.0 - t);
                    [
                        ((600.0 + 240.0 * open) * size, 130.0, 0.0),
                        ((1720.0 + 450.0 * open) * size, 190.0, -2.0),
                        (3550.0 * size, 300.0, -22.0),
                    ]
                },
            );
            add(&mut out, at, &cluck, gain * random.between(0.9, 1.0));
            at += along(&[(0.0, 0.046), (0.4, 0.055), (0.6, 0.09), (0.8, 0.12), (1.0, 0.145)], x)
                * random.between(0.97, 1.03);
        }
        at += random.between(0.3, 0.42);
    } else {
        at += random.between(0.15, 0.25);
    }
    for i in 0..[4, 3, 5, 0][variant % 4] {
        let go = rattle(
            random,
            0.04,
            0.1,
            |_| 118.0 * size,
            |x| along(&[(0.0, 1.0), (0.7, 0.9), (1.0, 0.3)], x),
            |_| [(780.0 * size, 160.0, -4.0), (1180.0 * size, 190.0, 0.0), (2300.0 * size, 250.0, -16.0)],
        );
        let back = rattle(
            random,
            0.16,
            0.1,
            |_| 107.0 * size,
            |x| along(&[(0.0, 0.2), (0.2, 0.7), (0.6, 0.9), (0.75, 0.4), (1.0, 0.12)], x),
            |x| {
                let low = along(&[(0.0, 600.0), (0.45, 755.0), (0.75, 660.0), (1.0, 595.0)], x);
                let high = along(&[(0.0, 950.0), (0.25, 1250.0), (0.5, 1770.0), (0.65, 1780.0), (1.0, 1130.0)], x);
                [(low * size, 140.0, -2.0), (high * size, 200.0, 0.0), (2260.0 * size, 250.0, -10.0)]
            },
        );
        let gain = along(&[(0.0, 0.6), (1.0, 0.85), (4.0, 0.75)], i as f32);
        add(&mut out, at, &go, gain);
        add(&mut out, at + 0.115, &back, gain);
        at += along(&[(0.0, 0.4), (4.0, 0.58)], i as f32) * random.between(0.96, 1.04);
    }
    out.truncate(((at + 0.05) * RATE) as usize);
    in_woods(&out, 0.6, 2500.0, 0.035)
}

/// A Canada goose's: a low croak that swells, and breaks into a short clear note.
pub(super) fn honk(random: &mut Random) -> Vec<f32> {
    let (croak, clear) = (random.between(0.12, 0.18), random.between(0.085, 0.12));
    let (low, high) = (random.between(142.0, 158.0), random.between(660.0, 740.0));
    let mut out = silence(croak + clear + 0.05);
    let growl = rattle(
        random,
        croak,
        0.05,
        |x| low * (0.92 + 0.1 * x),
        |x| along(&[(0.0, 0.15), (0.3, 0.4), (0.7, 0.65), (0.9, 1.0), (1.0, 0.9)], x),
        |x| {
            [
                (700.0, 220.0, -4.0),
                (1130.0 + 180.0 * x, 170.0, 0.0),
                (2140.0, 160.0, -11.0),
                (3600.0, 260.0, -18.0),
                (4500.0, 300.0, -22.0),
            ]
        },
    );
    add(&mut out, 0.0, &growl, 2.1);
    let bend = [(0.0, 0.9), (0.1, 0.99), (0.25, 1.0), (0.5, 0.99), (0.65, 0.95), (0.85, 0.85), (1.0, 0.76)];
    let overtones: &Overtones = &[
        (0.0, &[-4.0, -7.0, -10.0, -17.0, -12.0, -15.0, -29.0]),
        (0.15, &[0.0, -3.0, -4.0, -13.0, -5.0, -9.0, -27.0]),
        (0.45, &[0.0, -4.0, -5.0, -14.0, -6.0, -10.0, -25.0]),
        (0.65, &[-2.0, -5.0, -10.0, -12.0, -10.0, -13.0, -15.0]),
        (0.85, &[-5.0, -8.0, -22.0, -19.0, -12.0, -20.0, -23.0]),
        (1.0, &[-11.0, -20.0, -30.0, -32.0, -27.0, -28.0, -32.0]),
    ];
    let note = sing(random, clear, |x| along(&bend, x) * high, overtones);
    add(&mut out, croak - 0.004, &fade(note, 0.008, 0.03), 0.8);
    in_woods(&out, 1.0, 2500.0, 0.045)
}

/// A great horned owl's: deep, and always in the same rhythm.
pub(super) fn hoot(random: &mut Random) -> Vec<f32> {
    let mut out = silence(3.0);
    let pitch = random.between(318.0, 345.0);
    let mut at = 0.0;
    // How long each is, until the next, and how loud.
    let notes = [(0.15, 0.33, 0.6), (0.24, 0.26, 0.8), (0.2, 0.83, 0.75), (0.4, 0.71, 1.0), (0.33, 0.4, 0.95)];
    // Recordings from far away have weaker overtones, but small speakers can play little else of it.
    let overtones: &Overtones = &[
        (0.0, &[-8.0, -24.0, -30.0, -42.0]),
        (0.25, &[0.0, -13.0, -20.0, -30.0]),
        (0.75, &[0.0, -14.0, -21.0, -31.0]),
        (1.0, &[-8.0, -26.0, -32.0, -44.0]),
    ];
    for (length, next, gain) in notes {
        let length = length * random.between(0.96, 1.06);
        let bend = [(0.0, 0.87), (0.15, 0.96), (0.35, 1.0), (0.7, 0.995), (0.87, 0.95), (1.0, 0.87)];
        let note = sing(random, length, |x| along(&bend, x) * pitch, overtones);
        add(&mut out, at, &fade(note, 0.05, 0.08), gain);
        at += next * random.between(0.97, 1.04);
    }
    out.truncate((at * RATE) as usize);
    in_woods(&out, 1.6, 1200.0, 0.045)
}

/// A white-tailed eagle's: many short yelps, each rising.
pub(super) fn scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(4.0);
    let pitch = random.between(0.96, 1.04);
    let count = 9 + random.between(0.0, 4.99) as usize;
    let mut at = 0.0;
    for i in 0..count {
        let length = random.between(0.05, 0.06);
        let pitch = pitch * random.between(0.985, 1.015);
        // Most break into a higher note at the end, and a few are all high.
        let bend: &[(f32, f32)] = match i {
            2 | 4 => &[(0.0, 1880.0), (0.3, 1990.0), (0.7, 2020.0), (1.0, 1920.0)],
            _ if random.next() > -0.3 => {
                &[(0.0, 1300.0), (0.12, 1500.0), (0.35, 1560.0), (0.62, 1650.0), (0.7, 1930.0), (1.0, 1900.0)]
            }
            _ => &[(0.0, 1300.0), (0.12, 1520.0), (0.4, 1590.0), (0.75, 1680.0), (1.0, 1650.0)],
        };
        let overtones: &Overtones = &[
            (0.0, &[-8.0, -20.0, -34.0, -40.0]),
            (0.2, &[-1.0, -12.0, -27.0, -36.0]),
            (0.5, &[-2.0, -7.0, -21.0, -30.0]),
            (0.8, &[0.0, -15.0, -27.0, -36.0]),
            (1.0, &[-8.0, -24.0, -34.0, -42.0]),
        ];
        let yelp = sing(random, length, |x| along(bend, x) * pitch, overtones);
        let gain = along(&[(0.0, 0.7), (0.2, 0.95), (0.7, 1.0), (1.0, 0.75)], i as f32 / count as f32);
        add(&mut out, at, &fade(yelp, 0.006, 0.012), gain);
        at += random.between(0.215, 0.24);
    }
    out.truncate((at * RATE) as usize);
    in_woods(&out, 1.0, 3000.0, 0.045)
}

/// A songbird's.
pub(super) fn song(kind: Kind, variant: usize, random: &mut Random) -> Vec<f32> {
    match kind {
        Kind::Warbler => warbler_song(variant, random),
        Kind::Chaffinch => chaffinch_song(variant, random),
        Kind::Robin => robin_song(variant, random),
        _ => great_tit_song(variant, random),
    }
}

/// A great tit's: "teacher, teacher", a high note and a longer lower one. It lives in the taiga all winter.
fn great_tit_song(variant: usize, random: &mut Random) -> Vec<f32> {
    let times = [4, 3, 5, 4][variant % 4];
    let pitch = random.between(0.95, 1.05);
    // How far apart the notes are differs from bird to bird.
    let (high, low) = (pitch * random.between(1.06, 1.2), pitch);
    let mut out = silence(times as f32 * 0.56 + 0.2);
    let mut at = 0.0;
    let overtones: &Overtones =
        &[(0.0, &[-6.0, -40.0]), (0.2, &[0.0, -30.0]), (0.8, &[-1.0, -30.0]), (1.0, &[-8.0, -40.0])];
    for i in 0..times {
        let loud = along(&[(0.0, 0.6), (1.0, 0.9), (2.0, 1.0)], i as f32);
        // It drops onto the high one in an instant.
        let tea = [(0.0, 5900.0), (0.07, 4500.0), (0.15, 3990.0), (0.5, 3900.0), (1.0, 3880.0)];
        let (short, long) = (random.between(0.085, 0.1), random.between(0.115, 0.13));
        let note = sing(random, short, |x| along(&tea, x) * high, overtones);
        add(&mut out, at, &fade(note, 0.012, 0.05), loud * 0.8);
        at += 0.3 * random.between(0.98, 1.02);
        let cher = [(0.0, 3640.0), (0.2, 3760.0), (0.5, 3800.0), (0.85, 3860.0), (1.0, 3840.0)];
        let note = sing(random, long, |x| along(&cher, x) * low, overtones);
        add(&mut out, at, &fade(note, 0.02, 0.03), loud);
        at += 0.215 * random.between(0.98, 1.02);
    }
    out.truncate((at * RATE) as usize);
    in_woods(&out, 0.9, 5000.0, 0.05)
}

/// A whistled note: how many milliseconds from its start to that of the next one; how loud it is, in decibels; and its
/// pitches, in Hz, at milliseconds from its start.
type Note<'a> = (f32, f32, &'a [(f32, f32)]);

/// Whistled notes, one after another. Each is a bit different every time.
fn whistled<'a>(random: &mut Random, notes: impl IntoIterator<Item = &'a Note<'a>>) -> Vec<f32> {
    let pitch = random.between(0.97, 1.03);
    let mut out = Vec::new();
    let mut at = 0.0;
    for &(next, loud, bend) in notes {
        let long = bend.last().map_or(0.0, |b| b.0);
        // It fades in and out past its ends.
        let (length, before) = (long / 1000.0 + 0.012, 5.0);
        let higher = pitch * random.between(0.99, 1.01);
        let note = sing(
            random,
            length,
            |x| along(bend, x * length * 1000.0 - before) * higher,
            &[(0.0, &[0.0, -34.0]), (1.0, &[0.0, -34.0])],
        );
        let edge = 0.3 * length;
        let note = fade(note, edge.min(0.012), edge.min(0.025));
        out.resize(out.len().max(((at + length) * RATE) as usize + 1), 0.0);
        add(&mut out, at, &note, decibels(loud) * random.between(0.9, 1.0));
        at += next / 1000.0 * random.between(0.98, 1.02);
    }
    in_woods(&out, 0.9, 5000.0, 0.05)
}

/// A willow warbler's: thin high notes that get louder, and then sink in a long, soft cadence.
fn warbler_song(variant: usize, random: &mut Random) -> Vec<f32> {
    const HIGH: [Note; 4] = [
        (154.0, -19.0, &[(0.0, 6500.0), (35.0, 5990.0), (49.0, 5000.0)]),
        (172.0, -14.0, &[(0.0, 6570.0), (47.0, 6170.0), (65.0, 5000.0)]),
        (190.0, -9.0, &[(0.0, 6600.0), (64.0, 6000.0), (90.0, 4200.0)]),
        (172.0, -4.0, &[(0.0, 6650.0), (54.0, 5870.0), (72.0, 5160.0), (94.0, 3750.0)]),
    ];
    const DOUBLE: Note = (
        213.0,
        -1.0,
        &[(0.0, 4000.0), (22.0, 4150.0), (62.0, 3970.0), (100.0, 4950.0), (118.0, 4700.0), (140.0, 3750.0)],
    );
    const DIP: Note = (
        215.0,
        -1.0,
        &[
            (0.0, 4030.0),
            (45.0, 3850.0),
            (80.0, 3190.0),
            (94.0, 3650.0),
            (107.0, 4380.0),
            (130.0, 4960.0),
            (142.0, 4800.0),
        ],
    );
    const DIP_HIGHER: Note = (
        200.0,
        -1.0,
        &[
            (0.0, 3870.0),
            (36.0, 3850.0),
            (72.0, 3000.0),
            (86.0, 3370.0),
            (100.0, 4360.0),
            (118.0, 5240.0),
            (132.0, 5100.0),
        ],
    );
    const ARC: Note = (
        212.0,
        -2.0,
        &[(0.0, 2600.0), (20.0, 3150.0), (50.0, 3600.0), (80.0, 3680.0), (115.0, 3130.0), (145.0, 2450.0)],
    );
    const ARC_LOWER: Note = (
        222.0,
        -2.6,
        &[(0.0, 2490.0), (15.0, 3010.0), (56.0, 3700.0), (81.0, 3520.0), (116.0, 2950.0), (145.0, 2240.0)],
    );
    const SINK: Note =
        (172.0, -5.0, &[(0.0, 4700.0), (7.0, 3640.0), (17.0, 3090.0), (64.0, 2940.0), (94.0, 2470.0), (110.0, 2090.0)]);
    const JUMP: Note = (
        197.0,
        -2.0,
        &[
            (0.0, 2140.0),
            (19.0, 2600.0),
            (68.0, 2620.0),
            (84.0, 3050.0),
            (100.0, 4280.0),
            (122.0, 2780.0),
            (132.0, 2570.0),
        ],
    );
    const RISE: Note = (0.0, -11.0, &[(0.0, 2110.0), (21.0, 2490.0), (64.0, 2470.0), (113.0, 2950.0), (157.0, 3600.0)]);
    const FALL: Note = (0.0, -14.0, &[(0.0, 3130.0), (18.0, 3120.0), (34.0, 2370.0), (73.0, 2440.0), (147.0, 2060.0)]);
    let rest: &[Note] = match variant % 4 {
        0 => &[DOUBLE, DIP, DIP_HIGHER, DIP_HIGHER, ARC, ARC_LOWER, SINK, JUMP, JUMP, RISE],
        1 => &[DOUBLE, DIP, DIP_HIGHER, ARC, ARC, SINK, SINK, JUMP, JUMP, FALL],
        2 => &[DOUBLE, DOUBLE, DIP, DIP, ARC, ARC, ARC_LOWER, SINK, SINK, JUMP, FALL],
        _ => &[DOUBLE, DIP_HIGHER, DIP_HIGHER, ARC, ARC_LOWER, ARC_LOWER, SINK, SINK, RISE],
    };
    whistled(random, HIGH[variant % 2..].iter().chain(rest))
}

/// A chaffinch's: chips that come faster and lower, and a flourish at the end.
fn chaffinch_song(variant: usize, random: &mut Random) -> Vec<f32> {
    // Two birds: what they sing differs from one to the next.
    if variant.is_multiple_of(2) {
        const CHIP: &[(f32, f32)] = &[(0.0, 4650.0), (6.0, 3990.0), (23.0, 3750.0), (34.0, 3700.0)];
        const DROP: &[(f32, f32)] = &[(0.0, 4400.0), (6.0, 3900.0), (14.0, 3230.0), (24.0, 2770.0), (32.0, 2650.0)];
        // It drops over and over as it sinks.
        let saw: Vec<_> = (0..14)
            .flat_map(|i| {
                let (from, middle) = (i as f32 * 20.5, 3900.0 * 0.947f32.powi(i));
                [(from, middle * 1.16), (from + 17.0, middle * 0.86)]
            })
            .collect();
        let (slow, quick) = ([6, 7][variant / 2 % 2], [9, 8][variant / 2 % 2]);
        let mut notes: Vec<Note> = Vec::new();
        notes.extend((0..slow).map(|i| (137.0, -14.0 + 9.0 * i as f32 / slow as f32, CHIP)));
        notes.extend((0..quick).map(|_| (69.5, -4.0, DROP)));
        notes.extend::<[Note; 5]>([
            (
                255.0,
                -1.5,
                &[
                    (0.0, 3300.0),
                    (18.0, 4600.0),
                    (30.0, 4000.0),
                    (46.0, 2500.0),
                    (66.0, 3500.0),
                    (90.0, 2900.0),
                    (125.0, 2350.0),
                    (175.0, 2000.0),
                ],
            ),
            (30.0, -12.0, &[(0.0, 4600.0), (6.0, 3000.0), (15.0, 2100.0)]),
            (
                475.0,
                0.0,
                &[(0.0, 1950.0), (12.0, 2260.0), (60.0, 2600.0), (100.0, 3100.0), (125.0, 3800.0), (150.0, 4080.0)],
            ),
            (350.0, -3.5, &saw),
            (0.0, -14.0, &[(0.0, 2000.0), (12.0, 3300.0), (25.0, 2500.0), (36.0, 2200.0)]),
        ]);
        return whistled(random, &notes);
    }
    const UP: &[(f32, f32)] = &[(0.0, 4600.0), (11.0, 5500.0)];
    const DOWN: &[(f32, f32)] = &[(0.0, 6800.0), (12.0, 6300.0), (26.0, 5600.0)];
    const FIRST: &[(f32, f32)] = &[(0.0, 3500.0), (12.0, 4400.0), (17.0, 6800.0), (22.0, 5600.0), (36.0, 2700.0)];
    const SECOND: &[(f32, f32)] = &[(0.0, 3300.0), (14.0, 2850.0), (28.0, 1750.0)];
    let (slow, quick) = ([6, 5][variant / 2 % 2], [10, 11][variant / 2 % 2]);
    let mut notes: Vec<Note> = Vec::new();
    for i in 0..slow {
        let loud = -14.0 + 9.0 * i as f32 / slow as f32;
        notes.extend::<[Note; 2]>([(36.0, loud - 3.0, UP), (92.0, loud, DOWN)]);
    }
    (0..quick).for_each(|_| notes.extend::<[Note; 2]>([(38.0, -5.0, FIRST), (66.0, -3.0, SECOND)]));
    notes.extend::<[Note; 2]>([
        (
            345.0,
            0.0,
            &[
                (0.0, 3100.0),
                (30.0, 3400.0),
                (55.0, 4000.0),
                (76.0, 4450.0),
                (90.0, 4000.0),
                (102.0, 3300.0),
                (130.0, 2700.0),
                (180.0, 2250.0),
                (250.0, 1900.0),
            ],
        ),
        (0.0, -12.0, &[(0.0, 3000.0), (15.0, 4900.0), (40.0, 2600.0)]),
    ]);
    whistled(random, &notes)
}

/// A robin's: high and thin, then suddenly a run of clear notes far below. It hardly ever sings the same again.
fn robin_song(variant: usize, random: &mut Random) -> Vec<f32> {
    const PHRASES: [&[Note]; 4] = [
        &[
            (115.0, -15.0, &[(0.0, 8250.0), (25.0, 8250.0), (35.0, 7900.0), (55.0, 6700.0)]),
            (55.0, -12.0, &[(0.0, 9000.0), (20.0, 8500.0), (42.0, 7300.0)]),
            (65.0, -13.0, &[(0.0, 7700.0), (8.0, 8400.0), (27.0, 8000.0)]),
            (
                94.0,
                -7.0,
                &[(0.0, 8400.0), (20.0, 8200.0), (30.0, 7000.0), (40.0, 5200.0), (58.0, 5150.0), (72.0, 3900.0)],
            ),
            (95.0, 0.0, &[(0.0, 4800.0), (22.0, 4900.0), (30.0, 5450.0), (43.0, 4000.0), (51.0, 3750.0)]),
            (82.0, -1.5, &[(0.0, 4750.0), (30.0, 4860.0), (40.0, 4050.0), (50.0, 4250.0)]),
            (85.0, -6.0, &[(0.0, 4650.0), (13.0, 4480.0), (30.0, 3750.0)]),
            (101.0, -8.0, &[(0.0, 3950.0), (18.0, 3500.0), (40.0, 4000.0)]),
            (81.0, -5.0, &[(0.0, 4650.0), (21.0, 4780.0), (30.0, 4060.0), (37.0, 4000.0)]),
            (90.0, -4.5, &[(0.0, 4500.0), (24.0, 4650.0), (49.0, 3850.0)]),
            (125.0, -2.0, &[(0.0, 4500.0), (29.0, 4580.0), (38.0, 4230.0), (54.0, 4590.0)]),
            (67.0, -8.0, &[(0.0, 7400.0), (14.0, 6490.0), (20.0, 5140.0), (36.0, 3600.0)]),
            (75.0, -2.0, &[(0.0, 4960.0), (27.0, 5290.0), (43.0, 4260.0), (60.0, 3700.0)]),
            (104.0, -1.5, &[(0.0, 4320.0), (18.0, 4425.0), (38.0, 4000.0)]),
            (106.0, -6.5, &[(0.0, 4350.0), (29.0, 4300.0), (45.0, 4040.0), (57.0, 4150.0)]),
            (
                155.0,
                -12.0,
                &[(0.0, 6900.0), (15.0, 6800.0), (35.0, 7650.0), (60.0, 7600.0), (85.0, 6800.0), (100.0, 5600.0)],
            ),
            (150.0, -10.0, &[(0.0, 5500.0), (20.0, 5700.0), (45.0, 6450.0), (87.0, 5900.0)]),
            (99.0, -3.0, &[(0.0, 4200.0), (20.0, 4890.0), (45.0, 4700.0), (58.0, 5500.0)]),
            (76.0, -5.0, &[(0.0, 5700.0), (10.0, 4830.0), (31.0, 3800.0)]),
            (75.0, -6.0, &[(0.0, 5850.0), (10.0, 4850.0), (30.0, 3500.0)]),
            (94.0, -1.0, &[(0.0, 6300.0), (33.0, 4985.0), (50.0, 4620.0), (73.0, 5280.0)]),
            (106.0, -6.0, &[(0.0, 5240.0), (15.0, 5140.0), (37.0, 3830.0), (50.0, 3550.0)]),
            (145.0, -11.0, &[(0.0, 7200.0), (33.0, 6080.0), (54.0, 5960.0), (87.0, 6450.0), (111.0, 5730.0)]),
            (0.0, -16.0, &[(0.0, 3700.0), (15.0, 3250.0), (27.0, 3450.0), (45.0, 2800.0)]),
        ],
        &[
            (84.0, -13.0, &[(0.0, 7800.0), (25.0, 8000.0), (50.0, 8100.0)]),
            (61.0, -14.0, &[(0.0, 8300.0), (20.0, 7950.0)]),
            (85.0, -11.0, &[(0.0, 7050.0), (13.0, 7250.0), (30.0, 6500.0)]),
            (72.0, -2.0, &[(0.0, 7400.0), (10.0, 7850.0), (31.0, 8180.0), (50.0, 8300.0)]),
            (94.0, -7.0, &[(0.0, 8500.0), (14.0, 8850.0), (45.0, 8700.0)]),
            (49.0, -2.0, &[(0.0, 8500.0), (15.0, 8700.0), (35.0, 8500.0)]),
            (75.0, -2.0, &[(0.0, 8100.0), (14.0, 8550.0), (41.0, 8170.0), (59.0, 8430.0), (70.0, 8100.0)]),
            (35.0, -7.0, &[(0.0, 8600.0), (25.0, 8200.0)]),
            (35.0, -8.0, &[(0.0, 8500.0), (25.0, 8150.0)]),
            (115.0, -9.0, &[(0.0, 8450.0), (25.0, 8100.0)]),
            (145.0, 0.0, &[(0.0, 3600.0), (10.0, 5000.0), (20.0, 3950.0), (70.0, 3950.0), (95.0, 3400.0)]),
            (80.0, -11.0, &[(0.0, 4300.0), (20.0, 3100.0), (45.0, 2900.0)]),
            (370.0, -14.0, &[(0.0, 3000.0), (15.0, 3150.0), (40.0, 2800.0)]),
            (
                280.0,
                -3.0,
                &[
                    (0.0, 6700.0),
                    (15.0, 5400.0),
                    (32.0, 4650.0),
                    (43.0, 4500.0),
                    (62.0, 3950.0),
                    (100.0, 3350.0),
                    (120.0, 2900.0),
                    (150.0, 2550.0),
                    (190.0, 2450.0),
                ],
            ),
            (99.0, -3.0, &[(0.0, 4000.0), (20.0, 3420.0), (45.0, 3330.0), (85.0, 3480.0)]),
            (91.0, 0.0, &[(0.0, 4300.0), (20.0, 4000.0), (54.0, 3360.0), (60.0, 3800.0), (80.0, 3150.0)]),
            (0.0, -10.0, &[(0.0, 3900.0), (30.0, 3250.0)]),
        ],
        &[
            (110.0, -13.0, &[(0.0, 4900.0), (15.0, 3700.0), (40.0, 4000.0)]),
            (140.0, -10.0, &[(0.0, 4250.0), (25.0, 4200.0), (35.0, 2800.0), (50.0, 2600.0)]),
            (100.0, -11.0, &[(0.0, 6000.0), (12.0, 5000.0), (30.0, 4500.0)]),
            (100.0, -7.0, &[(0.0, 5500.0), (15.0, 3300.0), (40.0, 3500.0), (60.0, 3600.0)]),
            (460.0, -9.0, &[(0.0, 4100.0), (20.0, 4150.0), (35.0, 2900.0), (50.0, 2500.0)]),
            (
                240.0,
                -4.0,
                &[
                    (0.0, 7500.0),
                    (15.0, 7900.0),
                    (35.0, 7950.0),
                    (46.0, 7300.0),
                    (60.0, 7800.0),
                    (95.0, 7100.0),
                    (110.0, 7950.0),
                    (160.0, 7600.0),
                ],
            ),
            (490.0, -9.0, &[(0.0, 4200.0), (30.0, 3600.0), (70.0, 3000.0), (150.0, 2800.0), (250.0, 2720.0)]),
            (210.0, -3.0, &[(0.0, 6950.0), (20.0, 6350.0), (45.0, 6250.0), (90.0, 6400.0)]),
            (45.0, -10.0, &[(0.0, 6300.0), (30.0, 6500.0)]),
            (142.0, -3.5, &[(0.0, 6600.0), (20.0, 7350.0), (63.0, 7900.0), (80.0, 8300.0)]),
            (147.0, 0.0, &[(0.0, 7100.0), (20.0, 7900.0), (60.0, 7950.0), (98.0, 8400.0), (110.0, 8000.0)]),
            (182.0, -4.0, &[(0.0, 7440.0), (40.0, 8000.0), (77.0, 8480.0), (129.0, 8700.0)]),
            (0.0, -9.0, &[(0.0, 4200.0), (10.0, 3050.0), (45.0, 2950.0), (110.0, 2700.0)]),
        ],
        &[
            (87.0, -11.0, &[(0.0, 4600.0), (15.0, 4000.0), (31.0, 4700.0)]),
            (100.0, -10.0, &[(0.0, 4260.0), (15.0, 4610.0), (44.0, 4070.0)]),
            (348.0, -11.0, &[(0.0, 4300.0), (17.0, 3420.0), (27.0, 3500.0)]),
            (90.0, -9.0, &[(0.0, 5000.0), (15.0, 7000.0), (37.0, 6650.0), (60.0, 4800.0)]),
            (90.0, -4.0, &[(0.0, 4300.0), (20.0, 6300.0), (26.0, 7400.0), (40.0, 6850.0), (75.0, 6500.0)]),
            (88.0, -7.0, &[(0.0, 4300.0), (12.0, 5800.0), (20.0, 6650.0), (60.0, 6430.0)]),
            (88.0, -7.0, &[(0.0, 4300.0), (12.0, 5900.0), (20.0, 6800.0), (70.0, 6170.0)]),
            (95.0, 0.0, &[(0.0, 4300.0), (8.0, 5270.0), (17.0, 5220.0), (30.0, 4700.0)]),
            (85.0, -3.0, &[(0.0, 4400.0), (12.0, 4750.0), (22.0, 4100.0), (38.0, 4100.0)]),
            (86.0, -10.0, &[(0.0, 4100.0), (12.0, 3500.0), (38.0, 3500.0)]),
            (314.0, -10.0, &[(0.0, 4000.0), (10.0, 3100.0), (50.0, 3000.0)]),
            (36.0, -9.0, &[(0.0, 6000.0), (15.0, 4000.0), (35.0, 3400.0)]),
            (40.0, -10.0, &[(0.0, 4400.0), (14.0, 4340.0), (31.0, 3300.0)]),
            (164.0, -11.0, &[(0.0, 3050.0), (17.0, 4500.0), (36.0, 3800.0), (48.0, 3000.0)]),
            (45.0, -11.0, &[(0.0, 6000.0), (19.0, 6700.0), (35.0, 5500.0)]),
            (45.0, -4.0, &[(0.0, 4860.0), (10.0, 4300.0), (23.0, 4450.0), (40.0, 3500.0)]),
            (45.0, -7.0, &[(0.0, 5000.0), (20.0, 4450.0), (38.0, 3500.0)]),
            (50.0, -9.0, &[(0.0, 4700.0), (25.0, 3500.0)]),
            (0.0, -13.0, &[(0.0, 3900.0), (19.0, 3300.0), (40.0, 3500.0)]),
        ],
    ];
    whistled(random, PHRASES[variant % 4])
}
