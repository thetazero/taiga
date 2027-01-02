use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.8, 2.6, -3.0], [2.8, 8.4, 3.4], EAGLE).fat(1.0),
        part([-2.3, 4.4, -4.2], [2.3, 9.6, -2.0], EAGLE).fat(1.0),
        // The pale head.
        part([-1.7, 8.6, -5.0], [1.7, 12.2, -1.6], PALE).head().down(1.6),
        part([-1.8, 11.0, -5.1], [1.8, 11.5, -3.2], EAGLE).head().down(1.6),
        part([-0.6, 9.5, -7.0], [0.6, 11.0, -5.0], BEAK).head().down(1.6),
        part([-0.45, 8.8, -7.3], [0.45, 10.2, -6.6], BEAK).head().down(1.6),
        part([-1.8, 10.2, -4.4], [1.8, 10.9, -3.7], DARK).head().shut(),
        // The white tail.
        part([-2.2, 2.8, 3.2], [2.2, 4.4, 5.0], EAGLE),
        part([-2.8, 2.9, 5.0], [2.8, 4.0, 8.0], PALE),
    ],
    legs: Legs { long: 2.8, thick: 1.2, aside: 1.5, along: 0.0, layer: BEAK },
    half: 2.8,
    middle: 5.5,
    lies: 1.8,
    wings: Some(Wings {
        span: 18.0,
        thick: 0.7,
        along: (-3.4, 3.2),
        height: 7.6,
        layer: EAGLE,
        tip: DARK,
        beats: 8.0,
        swings: 0.8,
        leans: 0.0,
    }),
    chick: Some(Chick { down: PALE, back: HARE }),
    ..Look::DEFAULT
};
