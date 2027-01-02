use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.5, 1.3, -2.2], [1.5, 4.0, 2.0], WOLF).fat(1.0),
        part([-1.2, 1.0, -1.6], [1.2, 1.4, 1.8], RUST).fat(1.0),
        part([-1.2, 3.2, -3.4], [1.2, 5.5, -1.0], WOLF).head().down(0.8),
        part([-1.25, 4.7, -3.2], [1.25, 5.6, -0.9], DARK).head().down(0.8),
        part([-0.35, 3.8, -4.4], [0.35, 4.5, -3.4], DARK).head().down(0.8),
        part([-1.3, 4.2, -3.0], [1.3, 4.7, -2.5], DARK).head().shut(),
        // The tail.
        part([-0.9, 2.4, 2.0], [0.9, 3.2, 5.6], WOLF),
        part([-1.2, 2.5, 2.0], [-0.9, 3.1, 5.2], RUST),
        part([0.9, 2.5, 2.0], [1.2, 3.1, 5.2], RUST),
    ],
    legs: Legs { long: 1.6, thick: 0.45, aside: 0.8, along: 0.0, layer: DARK },
    half: 1.8,
    middle: 2.6,
    lies: 1.0,
    wings: Some(Wings {
        span: 5.5,
        thick: 0.5,
        along: (-1.6, 1.6),
        height: 3.8,
        layer: WOLF,
        tip: RUST,
        beats: 26.0,
        swings: 0.8,
        leans: 0.0,
    }),
    chick: Some(Chick { down: RAT, back: WOLF }),
    ..Look::DEFAULT
};
