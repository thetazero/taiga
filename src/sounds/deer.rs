//! The sounds of deer and sheep. Pitches, overtones and rhythms are measured from recordings: a red deer stag's roar, an elk
//! cow's bark and a reindeer's grunt.

use super::birds::{along, fade, in_woods, rattle, sing};
use super::*;

/// One sharp bark. It's a clear, high tone at first, which at once breaks into a hoarse one.
pub(super) fn bark(random: &mut Random) -> Vec<f32> {
    let length = random.between(0.25, 0.31);
    let size = random.between(0.9, 1.08);
    let mut dry = silence(length);
    let rise = [(0.0, 1650.0), (0.15, 1850.0), (0.45, 1950.0), (1.0, 1300.0)];
    let tone =
        sing(random, length, |x| size * along(&rise, x), &[(0.0, &[0.0, -14.0, -26.0]), (0.4, &[0.0, -5.0, -20.0])]);
    let clear = [(0.0, 0.0), (0.1, 0.5), (0.3, 1.0), (0.42, 0.4), (0.55, 0.08), (0.7, 0.0)];
    for (i, (to, x)) in dry.iter_mut().zip(tone).enumerate() {
        *to += 0.5 * x * along(&clear, i as f32 / RATE / length);
    }
    let throat = Throat {
        resonances: [(1000.0, 4.0, 0.4), (1450.0, 5.0, 1.2), (1900.0, 5.0, 1.8), (3700.0, 4.0, 1.2)],
        top: 4200.0,
        breath: 0.5,
        shudder: (60.0, 0.2),
    };
    let hoarse = [(0.0, 0.0), (0.2, 0.15), (0.42, 1.0), (0.7, 0.8), (0.85, 0.35), (1.0, 0.0)];
    let mut broken = cry(random, length, &throat, |t| {
        let x = t / length;
        Moment { pitch: size * (390.0 - 110.0 * x), gain: along(&hoarse, x), open: size * (1.15 - 0.3 * x), rough: 0.5 }
    });
    // A bark has nothing low in it.
    for _ in 0..2 {
        let mut thin = Filter::new(RATE, 900.0, 0.8);
        broken.iter_mut().for_each(|x| *x = thin.split(*x)[2]);
    }
    normalize(&mut broken);
    add(&mut dry, 0.0, &broken, 1.0);
    in_woods(&fade(dry, 0.012, 0.06), 0.6, 2200.0, 0.05)
}

/// Short and low, from a nearly closed mouth. Often there are two.
pub(super) fn grunt(random: &mut Random) -> Vec<f32> {
    let count = 1 + (random.between(0.0, 1.99) as usize);
    let pitch = random.between(58.0, 68.0);
    let size = random.between(0.93, 1.07);
    let mut out = silence(0.95);
    let mut at = 0.0;
    for i in 0..count {
        let length = random.between(0.19, 0.26);
        let note = rattle(
            random,
            length,
            0.5,
            |x| pitch * along(&[(0.0, 0.9), (0.4, 1.08), (1.0, 0.92)], x),
            |x| along(&[(0.0, 0.2), (0.3, 1.0), (0.8, 0.85), (1.0, 0.4)], x),
            |x| {
                let open = size * along(&[(0.0, 0.92), (0.5, 1.0), (1.0, 0.96)], x);
                [
                    (115.0, 70.0, -15.0),
                    (320.0 * open, 110.0, 0.0),
                    (750.0 * open, 350.0, -14.0),
                    (1400.0 * open, 260.0, -9.0),
                    (1900.0 * open, 150.0, -3.0),
                    (2900.0 * open, 300.0, -8.0),
                    (3600.0 * open, 400.0, -10.0),
                ]
            },
        );
        add(&mut out, at, &fade(note, 0.03, 0.05), if i == 0 { 1.0 } else { 0.8 });
        at += length + random.between(0.18, 0.3);
    }
    out.truncate(((at + 0.05).min(0.95) * RATE) as usize);
    out
}

/// One roar of a stag. It stretches its throat as it starts, so that its voice gets deeper without its pitch doing so.
fn roar(random: &mut Random, length: f32, pitch: f32) -> Vec<f32> {
    let throat = Throat {
        resonances: [
            (235.0, 4.0, 0.3),
            (520.0, 5.0, 0.6),
            (930.0, 5.0, 2.2),
            (1270.0, 6.0, 3.2),
            (1750.0, 6.0, 1.8),
            (2350.0, 7.0, 5.0),
            (3450.0, 6.0, 4.5),
        ],
        top: 4300.0,
        breath: 0.12,
        shudder: (31.0, 0.12),
    };
    let stretched = random.between(0.2, 0.32);
    let drift = wander(random, 2.5);
    // It breaks up at both ends, and rings in between.
    let rough = [(0.0, 0.6), (0.3, 0.4), (0.45, 0.06), (0.8, 0.06), (0.92, 0.3), (1.0, 0.55)];
    cry(random, length, &throat, |t| {
        let x = t / length;
        Moment {
            pitch: pitch * along(&[(0.0, 0.88), (0.35, 1.0), (0.75, 1.0), (1.0, 0.82)], x) * (1.0 + 0.015 * drift(t)),
            // It stops at once, as its breath runs out.
            gain: along(&[(0.0, 0.25), (0.18, 0.65), (0.4, 1.0), (0.85, 0.8), (1.0, 0.55)], x)
                * envelope(t, length, 0.06, 0.07),
            open: along(&[(0.0, 1.32), (stretched, 1.03), (1.0, 1.0)], x),
            rough: along(&rough, x),
        }
    })
}

/// A stag's roar, with a shorter one before or after it.
pub(super) fn bellow(random: &mut Random) -> Vec<f32> {
    let pitch = random.between(112.0, 130.0);
    let (long, short) = (random.between(1.5, 2.1), random.between(0.24, 0.6));
    let gap = random.between(0.22, 0.4);
    let (first, second) = if random.next() < 0.0 { (short, long) } else { (long, short) };
    let mut dry = silence(long + short + gap);
    for (at, length) in [(0.0, first), (first + gap, second)] {
        let one = roar(random, length, if length == long { pitch } else { pitch * 0.92 });
        add(&mut dry, at, &one, if length == long { 1.0 } else { 0.7 });
    }
    // Its lowest tone is hardly heard.
    let mut thin = Filter::new(RATE, 210.0, 0.8);
    dry.iter_mut().for_each(|x| *x = thin.split(*x)[2]);
    in_woods(&dry, 1.3, 1500.0, 0.12)
}

/// A sheep's: its voice shakes all the way through, and starts and ends with its mouth nearly closed.
pub(super) fn bleat(random: &mut Random) -> Vec<f32> {
    let length = random.between(0.6, 0.95);
    let pitch = random.between(165.0, 205.0);
    let shakes = random.between(7.5, 9.5);
    let throat = Throat {
        resonances: [(520.0, 5.0, 1.0), (1050.0, 5.0, 1.4), (1750.0, 6.0, 1.1), (2900.0, 5.0, 0.9)],
        top: 4200.0,
        breath: 0.12,
        shudder: (shakes, 0.1),
    };
    let dry = cry(random, length, &throat, |t| {
        let x = t / length;
        let shake = (t * shakes * std::f32::consts::TAU).sin();
        Moment {
            pitch: pitch * along(&[(0.0, 0.92), (0.2, 1.06), (0.7, 1.0), (1.0, 0.86)], x) * (1.0 + 0.04 * shake),
            gain: along(&[(0.0, 0.2), (0.15, 1.0), (0.7, 0.8), (1.0, 0.3)], x)
                * (0.72 + 0.28 * shake)
                * envelope(t, length, 0.04, 0.1),
            open: along(&[(0.0, 0.7), (0.2, 1.1), (0.8, 1.05), (1.0, 0.85)], x),
            rough: 0.12,
        }
    });
    in_woods(&dry, 0.6, 2200.0, 0.05)
}
