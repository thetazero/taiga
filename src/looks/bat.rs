use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.4, 2.0, -1.3], [1.4, 6.2, 1.3], RAT),
        part([-1.1, 3.4, -1.7], [1.1, 6.0, -1.0], PALE),
        // The head.
        part([-1.2, 5.9, -1.9], [1.2, 8.0, 0.9], RAT),
        part([-0.6, 6.2, -2.5], [0.6, 7.1, -1.8], DARK),
        part([-1.5, 7.6, -0.8], [-0.4, 10.0, -0.3], DARK),
        part([0.4, 7.6, -0.8], [1.5, 10.0, -0.3], DARK),
    ],
    legs: Legs { long: 2.0, thick: 0.6, aside: 0.8, along: 0.0, layer: DARK },
    half: 1.4,
    middle: 4.2,
    lies: 0.0,
    // Of skin.
    wings: Some(Wings {
        span: 9.0,
        thick: 0.3,
        along: (-1.6, 2.6),
        height: 5.2,
        layer: PADDLE,
        tip: DARK,
        beats: 22.0,
    }),
    ..Look::DEFAULT
};
