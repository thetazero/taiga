use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.3, 1.8, -3.2], [2.3, 6.0, 3.4], PLUMAGE).fat(1.0),
        part([-1.7, 2.6, -4.2], [1.7, 6.4, -2.6], PLUMAGE).fat(1.0),
        part([-1.8, 1.5, -2.4], [1.8, 2.0, 2.6], PALE).fat(1.0),
        part([-1.1, 5.6, -4.4], [1.1, 8.4, -2.6], PLUMAGE).down(2.0),
        part([-1.2, 7.6, -5.2], [1.2, 9.6, -2.8], PLUMAGE).head().down(2.0),
        part([-0.4, 7.9, -6.4], [0.4, 8.6, -5.2], DARK).head().down(2.0),
        part([-1.3, 8.3, -4.7], [1.3, 8.9, -4.1], DARK).head().shut(),
        // Red over its eyes.
        part([-1.35, 8.95, -4.9], [1.35, 9.4, -3.8], RUST).head().down(2.0),
        // The tail.
        part([-1.8, 3.6, 3.2], [1.8, 5.2, 5.4], PLUMAGE),
        part([-2.3, 3.7, 5.4], [2.3, 4.9, 7.0], DARK),
        part([-2.3, 3.7, 7.0], [2.3, 4.9, 7.5], PALE),
    ],
    legs: Legs { long: 2.2, thick: 0.7, aside: 1.1, along: 0.0, layer: PALE },
    half: 2.6,
    middle: 4.0,
    lies: 1.5,
    wings: Some(Wings {
        span: 8.0,
        thick: 0.6,
        along: (-2.6, 2.4),
        height: 5.6,
        layer: PLUMAGE,
        tip: DARK,
        beats: 26.0,
        swings: 0.8,
        leans: 0.0,
    }),
    chick: Some(Chick { down: YELLOW, back: PLUMAGE }),
    ..Look::DEFAULT
};
