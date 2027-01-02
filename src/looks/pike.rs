use super::*;

/// How far back its tail starts to bend, in sixteenths of a block.
const TAIL: f32 = 5.2;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.1, 1.3, -6.5], [2.1, 6.5, TAIL], PIKE).fat(1.0),
        part([-1.8, 0.9, -6.5], [1.8, 1.7, TAIL], PALE).fat(1.0),
        // A long, flat snout.
        part([-1.8, 1.8, -10.4], [1.8, 5.9, -6.5], PIKE).head(),
        part([-1.4, 2.3, -15.0], [1.4, 4.2, -10.4], PIKE).head(),
        part([-1.3, 1.6, -15.5], [1.3, 2.3, -10.4], PALE).head(),
        part([-1.9, 4.4, -9.9], [1.9, 5.3, -9.0], DARK).head(),
        // Fins.
        part([-2.0, 0.1, -5.5], [-1.6, 1.6, -3.6], FIN).fat(1.0),
        part([1.6, 0.1, -5.5], [2.0, 1.6, -3.6], FIN).fat(1.0),
        part([-1.7, 0.0, 1.3], [-1.3, 1.3, 3.1], FIN).fat(1.0),
        part([1.3, 0.0, 1.3], [1.7, 1.3, 3.1], FIN).fat(1.0),
        // The tail, with the other fins far back.
        part([-1.6, 2.0, TAIL], [1.6, 6.0, 10.4], PIKE),
        part([-0.3, 6.0, 6.0], [0.3, 8.6, 9.6], RUST),
        part([-0.3, -0.1, 6.2], [0.3, 2.0, 9.6], RUST),
        part([-0.9, 2.9, 10.4], [0.9, 5.1, 13.0], PIKE),
        part([-0.3, 4.2, 13.0], [0.3, 7.5, 16.1], RUST),
        part([-0.3, 0.5, 13.0], [0.3, 3.8, 16.1], RUST),
    ],
    legs: Legs::NONE,
    hips: &[],
    half: 2.1,
    middle: 3.9,
    lies: 0.0,
    tail: Some(Tail { up: 0.0, back: TAIL, moves: Tails::Wags }),
    ..Look::DEFAULT
};
