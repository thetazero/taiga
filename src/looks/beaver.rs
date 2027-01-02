use super::*;

/// How far back its tail starts, in sixteenths of a block.
const TAIL: f32 = 8.5;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-4.0, 1.2, -4.0], [4.0, 8.0, 3.0], BEAVER).fat(1.0),
        // The rump is the highest.
        part([-4.7, 1.0, 0.0], [4.7, 9.0, 7.0], BEAVER).fat(1.0),
        part([-3.6, 1.2, 7.0], [3.6, 7.0, TAIL], BEAVER).fat(1.0),
        // The head.
        part([-2.9, 3.0, -8.5], [2.9, 8.0, -4.0], BEAVER).head().down(1.2),
        part([-2.0, 3.0, -10.2], [2.0, 5.8, -8.5], DEER).head().down(1.2),
        part([-0.9, 5.0, -10.6], [0.9, 6.2, -9.8], DARK).head().down(1.2),
        // The teeth.
        part([-0.7, 2.2, -10.3], [0.7, 3.2, -9.8], PALE).head().down(1.2),
        part([-3.0, 6.0, -8.0], [3.0, 6.9, -7.2], DARK).head().shut(),
        part([-3.2, 7.2, -5.6], [-1.9, 8.8, -4.9], DARK).head().down(1.2),
        part([1.9, 7.2, -5.6], [3.2, 8.8, -4.9], DARK).head().down(1.2),
        // The tail.
        part([-1.8, 1.4, TAIL], [1.8, 3.2, 10.5], BEAVER),
        part([-3.2, 1.5, 10.5], [3.2, 2.5, 17.0], PADDLE),
        part([-2.3, 1.55, 17.0], [2.3, 2.45, 18.5], PADDLE),
    ],
    legs: Legs { long: 2.2, thick: 2.0, aside: 3.2, along: 3.6, layer: DARK },
    half: 4.7,
    middle: 5.0,
    lies: 1.0,
    tail: Some(Tail { up: 2.0, back: TAIL, moves: Tails::Flaps }),
    on_snow: true,
    holds: Holds::Log { long: 14.0, at: (3.3, -11.6), thick: (4.2, 3.2) },
    ..Look::DEFAULT
};
