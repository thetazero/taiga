use super::*;

/// How far back its tail starts to bend, in sixteenths of a block.
const TAIL: f32 = 3.5;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.96, 1.68, -6.3], [1.96, 7.28, TAIL], SALMON).fat(1.0),
        // A dark back, and a pale belly.
        part([-1.54, 7.0, -6.16], [1.54, 7.84, TAIL], WOLF).fat(1.0),
        part([-1.68, 1.12, -6.16], [1.68, 2.1, TAIL], PALE).fat(1.0),
        part([-1.68, 2.24, -9.8], [1.68, 6.72, -6.3], SALMON).head(),
        part([-1.12, 2.66, -11.48], [1.12, 5.04, -9.8], SALMON).head(),
        part([-1.75, 4.76, -9.24], [1.75, 5.74, -8.26], DARK).head(),
        // Fins.
        part([-0.21, 7.84, -2.24], [0.21, 9.8, 0.84], WOLF),
        part([-1.96, 0.28, -5.6], [-1.54, 1.82, -3.92], WOLF).fat(1.0),
        part([1.54, 0.28, -5.6], [1.96, 1.82, -3.92], WOLF).fat(1.0),
        // The tail.
        part([-1.4, 2.38, TAIL], [1.4, 6.72, 7.56], SALMON),
        part([-0.21, 6.72, 5.32], [0.21, 7.84, 6.44], WOLF),
        part([-0.21, 0.98, 4.2], [0.21, 2.52, 6.44], WOLF),
        part([-0.84, 3.36, 7.56], [0.84, 5.74, 9.8], SALMON),
        part([-0.21, 4.62, 9.8], [0.21, 7.84, 12.6], WOLF),
        part([-0.21, 1.26, 9.8], [0.21, 4.48, 12.6], WOLF),
    ],
    legs: Legs::NONE,
    hips: &[],
    half: 2.0,
    middle: 4.5,
    lies: 0.0,
    tail: Some(Tail { up: 0.0, back: TAIL, moves: Tails::Wags }),
    ..Look::DEFAULT
};
