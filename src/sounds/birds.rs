//! The birds' sounds. They're made to match recordings of real birds: of each, the closest that lives in a taiga.

use super::*;

/// A whistle, with how loud each of its overtones is, the first of which is the tone itself. `at` is its frequency and
/// loudness for each time.
fn pipe(length: f32, overtones: &[f32], at: impl Fn(f32) -> (f32, f32)) -> Vec<f32> {
    let mut phase = 0.0;
    each(length, |t| {
        let (frequency, gain) = at(t);
        phase = (phase + frequency / RATE) % 1.0;
        // None that are too high to be played.
        let heard = overtones.iter().zip(1..).filter(|(_, i)| frequency * (*i as f32) < RATE * 0.45);
        heard.map(|(g, i)| (phase * i as f32 * TAU).sin() * g).sum::<f32>() * gain
    })
}

/// How it changes: values at times, with a smooth curve through them.
fn along(points: &[(f32, f32)], t: f32) -> f32 {
    let i = points.partition_point(|p| p.0 <= t);
    if i == 0 || i == points.len() {
        return points[i.saturating_sub(1)].1;
    }
    let slope = |i: usize| {
        let ((t0, a), (t1, b)) = (points[i.saturating_sub(1)], points[(i + 1).min(points.len() - 1)]);
        (b - a) / (t1 - t0)
    };
    let ((t0, a), (t1, b)) = (points[i - 1], points[i]);
    let (step, x) = (t1 - t0, (t - t0) / (t1 - t0));
    let curve = (slope(i - 1) * step - (b - a)) * (1.0 - x) - (slope(i) * step - (b - a)) * x;
    a + (b - a) * x + curve * x * (1.0 - x)
}

/// It's heard in the woods: it echoes for some seconds, without what's above a frequency.
fn in_woods(random: &mut Random, dry: &[f32], seconds: f32, top: f32, loud: f32) -> Vec<f32> {
    let mut dull = Filter::new(RATE, top, 0.6);
    let mut echo = dry.to_vec();
    echo.extend(silence(seconds * 0.1));
    echo.iter_mut().for_each(|x| *x = dull.split(*x)[0]);
    let mut out = silence(dry.len() as f32 / RATE + seconds * 1.2);
    add(&mut out, 0.0, dry, 1.0);
    const ECHOES: usize = 24;
    for i in 0..ECHOES {
        let x = (i as f32 + random.between(0.0, 1.0)) / ECHOES as f32;
        let sign = if random.next() > 0.0 { 1.0 } else { -1.0 };
        add(&mut out, 0.015 + seconds * x.powf(1.5), &echo, sign * loud * 0.3 * (-x * 4.0).exp());
    }
    out
}

/// Beats of the wings, slower and farther off.
pub(super) fn wings(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.7);
    let every = random.between(0.082, 0.098);
    let (mut at, mut i) = (0.0f32, 0);
    while at < 1.4 {
        let gain = (0.55 + 0.25 * i as f32).min(1.0) * (-(at / 0.75).powi(2)).exp() * random.between(0.75, 1.0);
        let length = random.between(0.07, 0.09);
        let (mut air, mut feathers) =
            (Filter::new(RATE, random.between(280.0, 400.0), 1.1), Filter::new(RATE, 1500.0, 0.6));
        // Air that's pushed down, and the feathers in it.
        let beat = each(length, |t| {
            let x = random.next();
            let push = envelope(t, length, 0.02, 0.05);
            let rustle = envelope(t, length, 0.008, 0.06);
            air.split(x)[1] * push * 3.0 + feathers.split(x)[2] * rustle * rustle * 0.26
        });
        add(&mut out, at, &beat, gain);
        // At first, they hit each other.
        if i < 7 && random.next() > -0.3 {
            let clap = each(0.02, |t| random.next() * (-t * 350.0).exp() * (t * 3000.0).min(1.0));
            add(&mut out, at + length * 0.3, &clap, gain * random.between(0.2, 0.7));
        }
        at += every * (1.0 + 0.25 * at) * random.between(0.94, 1.06);
        i += 1;
    }
    out
}

/// A Siberian jay's: it mews, or whistles.
pub(super) fn jay_call(variant: usize, random: &mut Random) -> Vec<f32> {
    let mut out = silence(2.0);
    let mut at = 0.0;
    let notes = [2, 3, 1, 4][variant % 4];
    let pitch = random.between(0.96, 1.04);
    for _ in 0..notes {
        let pitch = pitch * random.between(0.97, 1.03);
        if variant % 2 == 0 {
            // Up quickly, and down slowly.
            let length = random.between(0.42, 0.52);
            let hoarse = wander(random, 45.0);
            let note = pipe(length, &[0.3, 1.0, 0.6, 0.18, 0.22, 0.1], |t| {
                let x = t / length;
                let bend = along(&[(0.0, 880.0), (0.12, 1230.0), (0.26, 1370.0), (0.45, 1270.0), (1.0, 830.0)], x);
                let gain = along(&[(0.0, 0.0), (0.06, 0.9), (0.3, 1.0), (0.5, 0.5), (1.0, 0.0)], x).max(0.0);
                (bend * pitch * (1.0 + 0.008 * hoarse(t)), gain)
            });
            add(&mut out, at, &note, 1.0);
            at += random.between(0.85, 1.05);
        } else {
            let length = random.between(0.11, 0.17);
            let note = pipe(length, &[1.0, 0.5, 0.1, 0.08], |t| {
                let x = t / length;
                let bend = along(&[(0.0, 1250.0), (0.3, 1500.0), (0.65, 1480.0), (1.0, 1150.0)], x);
                (bend * pitch * 1.2, envelope(t, length, 0.03, 0.06))
            });
            add(&mut out, at, &note, random.between(0.8, 1.0));
            at += random.between(0.28, 0.42);
        }
    }
    out.truncate(((at + 0.3) * RATE) as usize);
    in_woods(random, &out, 0.5, 3000.0, 0.5)
}

/// Harsh, two or three times, the first one longest.
pub(super) fn jay_scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(1.5);
    let mut at = 0.0;
    let pitch = random.between(0.93, 1.07);
    for i in 0..2 + (random.between(0.0, 1.99) as usize) {
        let length = if i == 0 { random.between(0.3, 0.36) } else { random.between(0.2, 0.25) };
        let mut filters = [(3200.0, 3.5), (4100.0, 3.5), (7300.0, 4.0)].map(|(f, s)| (f, s, Filter::new(RATE, f, s)));
        let mut low = Filter::new(RATE, 2400.0, 1.0);
        let (mut phase, mut jitter, mut loud) = (0.0f32, 1.0, 1.0);
        let mut count = 0;
        let scream = each(length, |t| {
            let x = t / length;
            let bend = pitch * along(&[(0.0, 0.85), (0.7, 1.05), (1.0, 0.95)], x);
            if count % 64 == 0 {
                filters.iter_mut().for_each(|(f, s, filter)| filter.tune(RATE, *f * bend, *s));
            }
            count += 1;
            // Nearly noise: a voice that's forced until it breaks.
            phase += 390.0 * bend * jitter / RATE;
            if phase >= 1.0 {
                phase -= 1.0;
                jitter = random.between(0.7, 1.3);
                loud = random.between(0.5, 1.0);
            }
            let source = low.split(loud * ((-phase * 7.0).exp() - 0.14) + 0.45 * loud * random.next())[2];
            let heard = filters.iter_mut().zip([1.0, 0.45, 0.28]).map(|((_, _, f), g)| f.split(source)[1] * g);
            heard.sum::<f32>() * envelope(t, length, 0.035, 0.04) * (0.7 + 0.3 * x)
        });
        add(&mut out, at, &scream, 1.0);
        // It ends in a squeal.
        let squeal = pipe(0.06, &[1.0, 0.4], |t| {
            (pitch * along(&[(0.0, 2900.0), (0.4, 3150.0), (1.0, 2000.0)], t / 0.06), envelope(t, 0.06, 0.02, 0.03))
        });
        add(&mut out, at + length - 0.05, &squeal, 0.05);
        at += length + random.between(0.07, 0.12);
    }
    out.truncate((at * RATE) as usize);
    in_woods(random, &out, 0.5, 4000.0, 0.5)
}

/// A willow grouse's: clucks, faster and faster until they run together, and often "go-back, go-back".
pub(super) fn grouse_call(variant: usize, random: &mut Random) -> Vec<f32> {
    let mut out = silence(6.0);
    let size = random.between(0.94, 1.06);
    let throat = Throat {
        resonances: [
            (430.0 * size, 3.0, 0.25),
            (1000.0 * size, 4.0, 0.6),
            (1450.0 * size, 5.0, 1.9),
            (2150.0 * size, 5.0, 1.7),
        ],
        top: 2900.0,
        breath: 0.12,
        rough: 0.3,
        shudder: (60.0, 0.1),
    };
    let clucks = 18 + random.between(0.0, 4.99) as usize;
    let mut at = 0.0;
    for i in 0..clucks {
        let x = i as f32 / clucks as f32;
        let length = 0.062 - 0.02 * x;
        let cluck = cry(random, length, &throat, |t| Moment {
            pitch: 165.0 + 60.0 * x,
            gain: envelope(t, length, 0.012, 0.03),
            open: 0.9 + 0.15 * x + 0.12 * t / length,
        });
        let gain = along(&[(0.0, 0.3), (0.5, 1.0), (0.8, 0.8), (1.0, 0.15)], x);
        add(&mut out, at, &cluck, gain * random.between(0.9, 1.0));
        at += along(&[(0.0, 0.3), (0.2, 0.18), (0.5, 0.125), (0.8, 0.072), (1.0, 0.056)], x);
    }
    if variant % 4 != 3 {
        at += random.between(0.3, 0.5);
        for i in 0..3 + variant % 2 {
            let go = cry(random, 0.06, &throat, |t| Moment {
                pitch: 190.0,
                gain: envelope(t, 0.06, 0.015, 0.03),
                open: 0.75,
            });
            let length = random.between(0.15, 0.18);
            let back = cry(random, length, &throat, |t| {
                let x = t / length;
                let up = along(&[(0.0, 0.0), (0.35, 1.0), (1.0, 0.1)], x);
                Moment { pitch: 190.0 + 70.0 * up, gain: envelope(t, length, 0.03, 0.08), open: 0.75 + 0.4 * up }
            });
            let gain = 0.8 - 0.1 * i as f32;
            add(&mut out, at, &go, gain * 0.6);
            add(&mut out, at + 0.1, &back, gain);
            at += random.between(0.38, 0.46);
        }
    }
    out.truncate(((at + 0.2) * RATE) as usize);
    // Or its few loudest peaks would leave the rest quiet.
    normalize(&mut out);
    out.iter_mut().for_each(|x| *x = (*x * 3.0).tanh());
    in_woods(random, &out, 0.4, 1800.0, 0.4)
}

/// A low croak that breaks into a clear note.
pub(super) fn honk(random: &mut Random) -> Vec<f32> {
    let (croak, clear) = (random.between(0.09, 0.17), random.between(0.11, 0.26));
    let length = croak + clear;
    let (low, high) = (random.between(140.0, 165.0), random.between(640.0, 760.0));
    let throat = Throat {
        resonances: [(720.0, 2.5, 0.5), (1450.0, 2.5, 1.6), (2300.0, 3.0, 2.0), (3700.0, 2.5, 3.5)],
        top: 5500.0,
        breath: 0.06,
        rough: 0.03,
        shudder: (30.0, 0.05),
    };
    let dry = cry(random, length, &throat, |t| {
        let x = (t - croak) / clear;
        let (pitch, gain) = if x < 0.0 {
            (low * (1.0 + 0.1 * t / croak), 0.22 + 0.3 * (t / croak).powi(2))
        } else {
            (high * along(&[(0.0, 0.9), (0.12, 1.0), (0.5, 0.99), (1.0, 0.82)], x), 1.0)
        };
        Moment { pitch, gain: gain * envelope(t, length, 0.04, 0.07), open: 1.0 }
    });
    in_woods(random, &dry, 0.9, 1800.0, 0.35)
}

/// A great horned owl's: deep, soft, and always in the same rhythm.
pub(super) fn hoot(random: &mut Random) -> Vec<f32> {
    let mut out = silence(3.0);
    let pitch = random.between(305.0, 345.0);
    let mut at = 0.0;
    // How long each is, until the next, and how loud.
    let notes = [(0.15, 0.31, 0.6), (0.2, 0.22, 0.8), (0.22, 0.85, 0.75), (0.42, 0.72, 1.0), (0.36, 0.5, 0.9)];
    for (length, next, gain) in notes {
        let length = length * random.between(0.95, 1.08);
        let mut filter = Filter::new(RATE, pitch, 3.0);
        let mut note = pipe(length, &[1.0, 0.05, 0.02], |t| {
            let bend = along(&[(0.0, 0.88), (0.2, 1.0), (0.75, 1.0), (1.0, 0.9)], t / length);
            (pitch * bend, envelope(t, length, 0.07, 0.11))
        });
        for (i, x) in note.iter_mut().enumerate() {
            *x += 0.05 * filter.split(random.next())[1] * envelope(i as f32 / RATE, length, 0.07, 0.1);
        }
        add(&mut out, at, &note, gain);
        at += next * random.between(0.96, 1.06);
    }
    out.truncate((at * RATE) as usize);
    in_woods(random, &out, 1.6, 700.0, 0.6)
}

/// A white-tailed eagle's: many short yelps, each rising.
pub(super) fn scream(random: &mut Random) -> Vec<f32> {
    let mut out = silence(4.0);
    let pitch = random.between(1480.0, 1620.0);
    let (count, every) = (9 + random.between(0.0, 4.99) as usize, random.between(0.21, 0.25));
    // From one of them on, it's higher.
    let higher = random.between(3.0, 7.0) as usize;
    let mut at = 0.0;
    for i in 0..count {
        let first = i == 0;
        let length = if first { 0.15 } else { random.between(0.065, 0.085) };
        let pitch = pitch
            * if first {
                0.85
            } else if i >= higher {
                1.25
            } else {
                1.0
            }
            * random.between(0.98, 1.02);
        let yelp = pipe(length, &[1.0, 0.42, 0.16, 0.06], |t| {
            let bend = along(&[(0.0, 0.72), (0.25, 0.94), (0.7, 1.06), (1.0, 1.08)], t / length);
            (pitch * bend, envelope(t, length, 0.012, 0.035))
        });
        let gain = along(&[(0.0, 0.6), (0.2, 1.0), (0.7, 0.9), (1.0, 0.5)], i as f32 / count as f32);
        add(&mut out, at, &yelp, gain);
        at += every * random.between(0.95, 1.05) * if first { 1.3 } else { 1.0 };
    }
    out.truncate((at * RATE) as usize);
    in_woods(random, &out, 1.0, 2500.0, 0.5)
}

/// Each variant is a song of its own: a great tit's, a willow warbler's, a chaffinch's and a robin's.
pub(super) fn song(variant: usize, random: &mut Random) -> Vec<f32> {
    // How many times each note is sung, how long it is, until the next, how loud, and its frequencies from start to
    // end.
    type Note = (usize, f32, f32, f32, &'static [f32]);
    const TIT: [Note; 2] =
        [(1, 0.13, 0.24, 0.8, &[3650., 3850., 3800.]), (1, 0.11, 0.28, 1.0, &[6200., 4350., 4250., 4200.])];
    const WARBLER: &[Note] = &[
        (5, 0.07, 0.122, 0.45, &[7500., 6300., 5400., 3600.]),
        (4, 0.1, 0.177, 0.8, &[5800., 5400., 4800., 3400.]),
        (1, 0.13, 0.2, 0.9, &[4900., 4600., 4300., 3500.]),
        (1, 0.11, 0.18, 0.9, &[4400., 3600., 3900.]),
        (1, 0.11, 0.18, 1.0, &[4400., 4800., 4100.]),
        (2, 0.15, 0.2, 1.0, &[3000., 3300., 4100., 4000.]),
        (2, 0.12, 0.18, 0.9, &[3300., 2500., 3200., 5000.]),
        (1, 0.17, 0.23, 1.0, &[4900., 4100., 3600., 3000.]),
        (2, 0.09, 0.12, 0.8, &[3000., 3700., 3100.]),
        (1, 0.15, 0.2, 0.7, &[3400., 2800., 2550., 2700.]),
        (2, 0.15, 0.22, 0.55, &[3300., 2500., 2350., 2700.]),
    ];
    const CHAFFINCH: &[Note] = &[
        (3, 0.06, 0.13, 0.5, &[7400., 6300., 5000.]),
        (10, 0.055, 0.085, 0.8, &[6000., 4400., 3500., 2800.]),
        (4, 0.08, 0.12, 1.0, &[6200., 4600., 3300., 3500.]),
        (4, 0.09, 0.135, 0.9, &[4400., 3000., 2600., 3000.]),
        (1, 0.09, 0.1, 0.9, &[3000., 4600., 6000.]),
        (1, 0.28, 0.3, 1.0, &[6500., 5000., 3800., 3300., 2400.]),
    ];
    const ROBIN: &[Note] = &[
        (3, 0.08, 0.13, 0.6, &[4000., 5000., 6400.]),
        (1, 0.08, 0.12, 0.5, &[8600., 7600., 7400.]),
        (1, 0.19, 0.27, 0.8, &[8200., 7600., 7000., 5500.]),
        (5, 0.045, 0.06, 0.8, &[5000., 4200., 3000.]),
        (2, 0.14, 0.19, 0.6, &[5800., 6500., 7600.]),
        (1, 0.1, 0.13, 0.7, &[8400., 7900., 7300.]),
        (1, 0.13, 0.18, 0.9, &[7600., 6500., 5000.]),
        (1, 0.16, 0.22, 1.0, &[4400., 3200., 2800., 3900.]),
        (1, 0.12, 0.16, 1.0, &[3900., 5800., 4300.]),
        (1, 0.09, 0.14, 0.8, &[6800., 6200., 5500.]),
        (2, 0.12, 0.16, 0.9, &[3000., 3900., 5000.]),
        (3, 0.06, 0.08, 0.6, &[5400., 4700., 4000.]),
    ];
    let notes = match variant % 4 {
        0 => TIT.repeat(4),
        1 => WARBLER.to_vec(),
        2 => CHAFFINCH.to_vec(),
        _ => ROBIN.to_vec(),
    };
    let mut out = silence(notes.iter().map(|n| n.0 as f32 * n.2 * 1.05).sum::<f32>() + 0.3);
    let mut at = 0.0;
    for (times, length, next, loud, pitches) in notes {
        let end = (pitches.len() - 1) as f32;
        for _ in 0..times {
            let (higher, louder) = (random.between(0.98, 1.02), random.between(0.85, 1.0));
            let curve: Vec<_> = pitches.iter().enumerate().map(|(i, f)| (i as f32 / end, f * higher)).collect();
            let note = pipe(length, &[1.0, 0.05], |t| {
                (along(&curve, t / length), envelope(t, length, 0.25 * length, 0.4 * length))
            });
            add(&mut out, at, &note, loud * louder);
            at += next * random.between(0.97, 1.03);
        }
    }
    in_woods(random, &out, 0.7, 5000.0, 0.4)
}
