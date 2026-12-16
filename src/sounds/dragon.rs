//! What an ice dragon sounds like: it roars, beats its wings, and breathes cold.

use super::*;

/// Far deeper than a bear, with a scream over it, and it echoes off the mountains.
pub(super) fn roar(random: &mut Random) -> Vec<f32> {
    let length = random.between(2.6, 3.4);
    let pitch = random.between(54.0, 66.0);
    let swell = wander(random, 5.0);
    let chest = Throat {
        resonances: [(110.0, 1.2, 1.2), (290.0, 2.2, 1.3), (640.0, 3.0, 1.2), (1500.0, 3.0, 0.25)],
        top: 2400.0,
        breath: 1.4,
        shudder: (random.between(15.0, 21.0), 0.5),
    };
    let peak = random.between(0.22, 0.32);
    let shape = move |along: f32| envelope(along, 1.0, peak, 0.6);
    let mut out = cry(random, length, &chest, |t| {
        let up = shape(t / length);
        Moment {
            pitch: pitch * (0.75 + 0.55 * up + 0.05 * swell(t)),
            gain: envelope(t, length, 0.25, 1.1) * (0.35 + 0.65 * up) * (0.8 + 0.35 * swell(t)),
            open: 0.7 + 0.5 * up,
            rough: 0.7,
        }
    });
    let drift = wander(random, 7.0);
    let throat = Throat {
        resonances: [(620.0, 2.0, 1.0), (1250.0, 4.0, 1.0), (2100.0, 4.0, 0.5), (3300.0, 3.0, 0.15)],
        top: 3200.0,
        breath: 0.5,
        shudder: (random.between(26.0, 34.0), 0.4),
    };
    let scream = cry(random, length, &throat, |t| {
        let up = shape(t / length);
        Moment {
            pitch: pitch * 5.2 * (0.7 + 0.5 * up + 0.04 * drift(t)),
            gain: 0.3 * up * up,
            open: 0.8 + 0.4 * up,
            rough: 0.35,
        }
    });
    add(&mut out, 0.0, &scream, 1.0);
    normalize(&mut out);
    out.iter_mut().for_each(|x| *x = (*x * 2.4).tanh());
    let mut far = silence(length + 2.2);
    add(&mut far, 0.0, &out, 1.0);
    let mut dull = Filter::new(RATE, 700.0, 0.7);
    let echo: Vec<f32> = out.iter().map(|&x| dull.split(x)[0]).collect();
    for i in 0..10 {
        let delay = 0.12 + 1.9 * ((i as f32 + random.between(0.0, 1.0)) / 10.0).powf(1.3);
        add(&mut far, delay, &echo, 0.16 * (-delay * 1.5).exp());
    }
    far
}

/// One beat of wings as wide as a house: a deep push of air.
pub(super) fn wing_beat(random: &mut Random) -> Vec<f32> {
    let length = random.between(0.5, 0.6);
    let mut low = Filter::new(RATE, random.between(95.0, 125.0), 1.2);
    let mut body = Filter::new(RATE, random.between(260.0, 330.0), 1.0);
    let torn = wander(random, 24.0);
    let mut out = each(length, |t| {
        let x = random.next();
        let push = envelope(t, length, 0.16, 0.34);
        (low.split(x)[0] * 3.2 + body.split(x)[1] * 0.8) * push * push * (1.0 + 0.35 * torn(t))
    });
    // The skin of them snaps tight.
    add(&mut out, 0.12, &thump(58.0, 0.06), 0.35);
    out
}

/// A long hiss, with ice that crackles in it.
pub(super) fn cold_breath(random: &mut Random) -> Vec<f32> {
    let length = 2.7;
    let mut filters = [(420.0, 0.9), (1500.0, 0.9), (4200.0, 0.8)].map(|(f, sharp)| Filter::new(RATE, f, sharp));
    let swell = wander(random, 9.0);
    let mut out = each(length, |t| {
        let x = random.next();
        let [throat, air, hiss] = [0, 1, 2].map(|i| filters[i].split(x)[1]);
        let gain = envelope(t, length, 0.18, 0.7) * (1.0 + 0.3 * swell(t));
        (0.9 * throat + 0.8 * air + 0.45 * hiss) * gain
    });
    for _ in 0..45 {
        let at = random.between(0.2, length - 0.3);
        let pitch = random.between(2600.0, 6200.0);
        let crack = each(0.025, |t| (t * pitch * TAU).sin() * (-t * 260.0).exp());
        add(&mut out, at, &crack, random.between(0.08, 0.3));
    }
    out
}
