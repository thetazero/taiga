//! What a cave spider sounds like when it's roused.

use super::*;

/// A dry hiss that comes in waves, over the clicks of its legs.
pub(super) fn hiss(random: &mut Random) -> Vec<f32> {
    let length = random.between(0.8, 1.1);
    let mut filters = [(1900.0, 1.4), (4600.0, 1.0)].map(|(f, sharp)| Filter::new(RATE, f, sharp));
    let shakes = random.between(24.0, 32.0);
    let mut out = each(length, |t| {
        let x = random.next();
        let [low, high] = [0, 1].map(|i| filters[i].split(x)[1]);
        let shake = 0.65 + 0.35 * (t * shakes * TAU).sin();
        (0.6 * low + high) * envelope(t, length, 0.08, 0.6) * shake
    });
    for _ in 0..9 {
        let (at, frequency) = (random.between(0.05, length - 0.3), random.between(1500.0, 2600.0));
        add(&mut out, at, &knock(random, frequency, 0.004), random.between(0.15, 0.4));
    }
    out
}
