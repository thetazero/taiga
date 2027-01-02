use super::*;

/// How far back its tail starts to bend, in sixteenths of a block.
const TAIL: f32 = 1.5;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.1, 1.2, -3.5], [1.1, 5.2, TAIL], SCALES),
        part([-0.9, 1.6, -5.2], [0.9, 4.4, -3.5], SCALES),
        part([-0.6, 1.9, -6.0], [0.6, 3.3, -5.2], SCALES),
        part([-1.0, 3.2, -4.9], [1.0, 3.9, -4.2], DARK),
        part([-0.9, 0.9, -3.4], [0.9, 1.5, TAIL], PALE),
        // Stripes.
        part([-1.15, 2.6, -2.6], [1.15, 5.25, -1.8], DARK),
        part([-1.15, 2.2, -0.7], [1.15, 5.25, 0.1], DARK),
        // Fins.
        part([-0.15, 5.2, -2.6], [0.15, 6.8, 0.8], DARK),
        part([-1.0, 0.2, -1.8], [-0.7, 1.2, -0.6], FIN),
        part([0.7, 0.2, -1.8], [1.0, 1.2, -0.6], FIN),
        // The tail.
        part([-0.8, 1.7, TAIL], [0.8, 4.6, 4.0], SCALES),
        part([-0.85, 2.2, 2.0], [0.85, 4.65, 2.7], DARK),
        part([-0.15, 0.8, 2.0], [0.15, 1.8, 3.4], FIN),
        part([-0.5, 2.3, 4.0], [0.5, 3.9, 5.2], SCALES),
        part([-0.15, 2.9, 5.2], [0.15, 5.0, 7.2], FIN),
        part([-0.15, 1.2, 5.2], [0.15, 3.3, 7.2], FIN),
    ],
    legs: Legs::NONE,
    half: 1.1,
    middle: 3.0,
    lies: 0.0,
    tail: Some(Tail { up: 0.0, back: TAIL, moves: Tails::Wags }),
    ..Look::DEFAULT
};
