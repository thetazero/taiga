use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.1, 1.0, -1.6], [1.1, 3.0, 1.4], OLIVE).fat(1.0),
        // The breast.
        part([-0.9, 0.8, -1.8], [0.9, 2.6, 0.6], PALE).fat(1.0),
        part([-1.0, 2.4, -2.4], [1.0, 4.2, -0.6], PALE).head().down(0.5),
        part([-1.05, 3.5, -2.2], [1.05, 4.3, -0.5], OLIVE).head().down(0.5),
        part([-0.25, 2.9, -3.1], [0.25, 3.4, -2.4], DARK).head().down(0.5),
        part([-1.08, 3.0, -2.0], [1.08, 3.4, -1.6], DARK).head().shut(),
        // The tail.
        part([-0.6, 1.8, 1.4], [0.6, 2.3, 3.4], OLIVE),
        part([-0.8, 1.9, 1.4], [0.8, 2.2, 2.4], OLIVE),
        // Yellow at its throat.
        part([-0.7, 2.0, -2.0], [0.7, 2.9, -1.0], YELLOW),
    ],
    legs: Legs { long: 1.1, thick: 0.35, aside: 0.55, along: 0.0, layer: DARK },
    half: 1.3,
    middle: 1.9,
    lies: 0.7,
    wings: Some(Wings {
        span: 3.8,
        thick: 0.35,
        along: (-1.0, 1.1),
        height: 2.9,
        layer: OLIVE,
        tip: OLIVE,
        beats: 26.0,
        swings: 0.8,
        leans: 0.0,
    }),
    chick: Some(Chick { down: RAT, back: OLIVE }),
    ..Look::DEFAULT
};
